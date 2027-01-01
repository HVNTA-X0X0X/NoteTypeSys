//! Multi-page WordCraft block-flow rich document canvas and galley cache.

use super::chrome::paint_letter_effects;
use super::chrome::paint_page_decorations;
use super::chrome::paint_wavy_underlines;
use super::inline_objects::{
    render_inline_chart, render_inline_form_control, render_inline_smartart, render_inline_wordart,
};
use super::table::{Letters, Whole, render_inline_table};
use crate::engine::autocorrect::AutocorrectPipeline;
use crate::engine::autocorrect::TextFix;
use crate::engine::pagesetup::PageSetup;
use crate::engine::richtext::BOLD;
use crate::engine::richtext::CharStyle;
use crate::engine::richtext::FlowMeta;
use crate::engine::richtext::ITALIC;
use crate::engine::richtext::STRIKE;
use crate::engine::richtext::SUB;
use crate::engine::richtext::SUPER;
use crate::engine::richtext::UNDERLINE;
use crate::engine::richtext::char_len;
use crate::engine::richtext::decode_runs;
use crate::engine::richtext::encode_runs;
use crate::engine::richtext::style_at;
use crate::engine::richtext::sync_attrs;
use crate::engine::richtext::u32_rgb;
use crate::engine::richtext::{CAPS, DOUBLE_STRIKE, HIDDEN};
use crate::engine::wordcraft::CrossBlockSelection;
use crate::engine::wordcraft::DocBlock;
use crate::engine::wordcraft::DocTable;
use crate::engine::wordcraft::DocViewMode;
use crate::engine::wordcraft::InlineDiffOp;
use crate::engine::wordcraft::MarkupMode;
use crate::engine::wordcraft::PageBlockSlice;
use crate::engine::wordcraft::TabLeader;
use crate::engine::wordcraft::WordCraftState;
use crate::engine::wordcraft::WordDocumentData;
use crate::engine::wordcraft::WordDrawer;
use crate::engine::wordcraft::baseline_paragraph;
use crate::engine::wordcraft::inline_word_diff;
use crate::engine::wordcraft::paginate_blocks;
use crate::engine::wordcraft::{
    ImageWrap, ParaProps, indent, marks_in, next_list_marker, plain_piece,
};
use crate::i18n::Said as _;
use crate::model::archive::NotebookAssets;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::spoken::Tip as _;
use crate::ui::theme::*;
use crate::ui::widgets::tool_chip;
use egui::Align;
use egui::Align2;
use egui::Color32;
use egui::CornerRadius;
use egui::FontId;
use egui::Frame;
use egui::Margin;
use egui::Rect;
use egui::RichText;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use egui::pos2;
use egui::vec2;

thread_local! {
    static PAGINATE_CACHE: std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<crate::engine::wordcraft::PageSlice>>)>> =
        const { std::cell::RefCell::new(None) };
    static PAGE_HEIGHTS: std::cell::RefCell<rustc_hash::FxHashMap<(uuid::Uuid, u64, usize, u32), f32>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
}

static FLOW_CACHE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Clear WordCraft pagination, baseline diff, page-height, galley, and autocorrect caches.
/// How a letter of a link or of the mention of a note is shown.
const UNSEEN: u8 = 1;
const LINK: u8 = 2;
const NOTE: u8 = 3;

/// Characters `a..b` of a text, one rectangle for every line.
fn range_rects(galley: &egui::Galley, at: egui::Pos2, a: usize, b: usize) -> Vec<Rect> {
    let end = galley.end().index.0;
    let (a, b) = (a.min(end), b.min(end));
    if a >= b {
        return Vec::new();
    }
    let place = |c: usize| {
        let c = egui::text::CCursor::new(c);
        (
            galley.layout_from_cursor(c).row,
            galley.pos_from_cursor(c).left(),
        )
    };
    let ((r0, x0), (r1, x1)) = (place(a), place(b));
    let row = |r: usize| {
        let mut rect = galley.rows.get(r)?.rect();
        if r == r0 {
            rect.min.x = x0;
        }
        if r == r1 {
            rect.max.x = x1;
        }
        (rect.width() > 0.0).then(|| rect.translate(at.to_vec2()))
    };
    (r0..=r1).filter_map(row).collect()
}

const fn within(block: usize, a: usize, b: usize) -> CrossBlockSelection {
    CrossBlockSelection {
        anchor_block: block,
        anchor_char: a,
        focus_block: block,
        focus_char: b,
    }
}

pub(crate) fn clear_caches() {
    PAGINATE_CACHE.with(|c| *c.borrow_mut() = None);
    PAGE_HEIGHTS.with(|c| c.borrow_mut().clear());
    forget_kept_text();
}

/// Only the text that was laid out.
pub(crate) fn forget_kept_text() {
    FLOW_CACHE_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn block_edit_id(doc_id: uuid::Uuid, blk_id: u32) -> egui::Id {
    egui::Id::unique(("wc_blk_p", doc_id, blk_id))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ParaGalleyKey {
    blk_id: u32,
    text_hash: u64,
    text_len: usize,
    runs_hash: u64,
    wrap_bits: u32,
    zoom_bits: u32,
    ppp_bits: u32,
    fb_rev: u64,
    find_hash: u64,
    flags_packed: u32,
}

#[inline]
pub(super) fn fast_hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

/// Runs `add` with colours that suit the paper, whatever the app theme is.
fn on_paper<R>(ui: &mut Ui, paper: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let look = crate::appearance::SurfaceLook {
        background: Some([paper.r(), paper.g(), paper.b()]),
        accent: None,
        corners: None,
        density: None,
    };
    ui.scope(|ui| with_surface(ui, look, add)).inner
}

#[inline]
pub(super) fn hash_runs(runs: &crate::engine::richtext::AttrRuns) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &(len, style) in runs {
        h ^= len as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
        let packed = (style.size_pt as u64)
            | ((style.flags as u64) << 16)
            | ((style.spacing as u8 as u64) << 24)
            | ((style.color as u64) << 32);
        let font = (style.font as u64).rotate_left(49);
        h ^= packed ^ (style.bg as u64).rotate_left(17) ^ font ^ (style.fx as u64).rotate_left(41);
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

/// UNIFIED Native Multi-Page Block-Flow Rich Document Canvas!
/// Zero-stutter per-paragraph Galley Caching, real FontBook typefaces, seamless Enter-split &
/// Backspace-merge across paragraph blocks, debounced typing Undo, caret-safe AutoFormat,
/// editable AllMarkup inline redlines, side-by-side book view, and page-bottom footnotes.
/// The text boxes and shapes of one page, those behind the text or those in front of it.
fn floats(
    ui: &mut Ui,
    words: &mut WordDocumentData,
    wc: &mut WordCraftState,
    slice: &crate::engine::wordcraft::PageSlice,
    (origin, scale): (egui::Pos2, f32),
    (read_only, ink): (bool, Color32),
    behind: bool,
) -> bool {
    let mut dirty = false;
    let mut delete = None;
    // The newest lies on top, wherever in the text its block is.
    let mut here: Vec<(u32, usize)> = slice
        .block_indices
        .iter()
        .filter_map(|&i| match words.blocks.get(i) {
            Some(DocBlock::Float(f)) if f.behind == behind => Some((f.id, i)),
            _ => None,
        })
        .collect();
    here.sort_unstable();
    for (_, i) in here {
        let Some(DocBlock::Float(mut float)) = words.blocks.get(i).cloned() else {
            continue;
        };
        let out = super::floating::show(ui, origin, scale, &mut float, read_only, ink);
        if out.before {
            wc.push_block_undo(&words.blocks);
        }
        if out.delete {
            delete = Some(i);
        } else if out.changed {
            words.blocks[i] = DocBlock::Float(float);
        }
        dirty |= out.changed || out.delete;
    }
    if let Some(i) = delete {
        words.blocks.remove(i);
    }
    dirty
}

#[allow(clippy::too_many_arguments)]
pub fn show_block_flow_document(
    ui: &mut Ui,
    doc_id: uuid::Uuid,
    doc_title: &str,
    doc_language: Option<&str>,
    fb: &crate::ui::text_editor::FontBook,
    meta: &FlowMeta,
    setup: &PageSetup,
    word_data: &mut WordDocumentData,
    assets: &mut NotebookAssets,
    wc: &mut WordCraftState,
    find_query: &str,
    find_match_case: bool,
    paper: Color32,
    ink: Color32,
    page_w: f32,
    paper_h_px: f32,
    margins_px: (i8, i8, i8, i8),
    zoom: f32,
    web_or_draft: bool,
) -> (bool, usize) {
    let mut dirty = false;
    let read_only = word_data.read_only || wc.view_mode == DocViewMode::ReadMode;
    let (m_top, m_right, m_bottom, m_left) = margins_px;
    let today = chrono::Local::now().said("%-d %B %Y");
    let has_header = !setup.header.trim().is_empty();
    let has_footer = !setup.footer.trim().is_empty();
    let side_by_side = wc.side_by_side && !web_or_draft && ui.available_width() > 760.0;
    let eff_page_w = if side_by_side {
        ((ui.available_width() - 28.0) * 0.5).min(page_w).max(300.0)
    } else {
        page_w
    };
    let inner_w = (eff_page_w - m_left as f32 - m_right as f32).max(160.0);
    let body_h = (paper_h_px - m_top as f32 - m_bottom as f32).max(240.0);

    let (pages, pag_sig): (
        std::sync::Arc<Vec<crate::engine::wordcraft::PageSlice>>,
        u64,
    ) = if web_or_draft {
        let all_idx: Vec<usize> = (0..word_data.blocks.len()).collect();
        let all_slices: Vec<PageBlockSlice> =
            all_idx.iter().copied().map(PageBlockSlice::whole).collect();
        (
            std::sync::Arc::new(vec![crate::engine::wordcraft::PageSlice {
                column_slices: vec![all_slices],
                block_indices: all_idx,
                landscape: setup.landscape,
                columns: 1,
                footnotes: Vec::new(),
            }]),
            0,
        )
    } else {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        doc_id.hash(&mut h);
        word_data.blocks.len().hash(&mut h);
        for b in &word_data.blocks {
            std::mem::discriminant(b).hash(&mut h);
            match b {
                DocBlock::Paragraph {
                    id,
                    text,
                    runs,
                    props,
                } => {
                    id.hash(&mut h);
                    text.hash(&mut h);
                    hash_runs(runs).hash(&mut h);
                    props.align.hash(&mut h);
                    props.line_spacing.map(f32::to_bits).hash(&mut h);
                    props.indent_left_mm.to_bits().hash(&mut h);
                    props.indent_right_mm.to_bits().hash(&mut h);
                    props.first_line_mm.to_bits().hash(&mut h);
                    props.space_before_pt.to_bits().hash(&mut h);
                    props.space_after_pt.map(f32::to_bits).hash(&mut h);
                    props.heading_level.hash(&mut h);
                    props.shade.hash(&mut h);
                    props.borders.hash(&mut h);
                    props.page_break_before.hash(&mut h);
                    props.keep_with_next.hash(&mut h);
                }
                DocBlock::Table(t) => {
                    t.id.hash(&mut h);
                    t.header_row.hash(&mut h);
                    t.rows.len().hash(&mut h);
                    for row in &t.rows {
                        row.len().hash(&mut h);
                        for cell in row {
                            cell.len().hash(&mut h);
                        }
                    }
                }
                DocBlock::Image {
                    id,
                    width_pct,
                    caption,
                    ..
                } => {
                    id.hash(&mut h);
                    width_pct.to_bits().hash(&mut h);
                    caption.hash(&mut h);
                }
                DocBlock::Equation {
                    id,
                    latex,
                    caption,
                    numbered,
                } => {
                    id.hash(&mut h);
                    latex.hash(&mut h);
                    caption.hash(&mut h);
                    numbered.hash(&mut h);
                }
                DocBlock::WordArt(w) => {
                    w.id.hash(&mut h);
                    w.text.hash(&mut h);
                    (w.style as u8).hash(&mut h);
                    w.size_pt.hash(&mut h);
                }
                DocBlock::PageBreak { id } => {
                    id.hash(&mut h);
                }
                DocBlock::SectionBreak {
                    id,
                    next_page,
                    landscape,
                    columns,
                } => {
                    id.hash(&mut h);
                    next_page.hash(&mut h);
                    landscape.hash(&mut h);
                    columns.hash(&mut h);
                }
                _ => {
                    b.id().hash(&mut h);
                }
            }
        }
        body_h.to_bits().hash(&mut h);
        inner_w.to_bits().hash(&mut h);
        zoom.to_bits().hash(&mut h);
        meta.default_size_pt.hash(&mut h);
        meta.line_spacing.to_bits().hash(&mut h);
        setup.landscape.hash(&mut h);
        setup.columns.hash(&mut h);
        setup.para_after_pt.to_bits().hash(&mut h);
        setup.widow_orphan.hash(&mut h);
        let sig = h.finish();
        let cached = PAGINATE_CACHE.with(|c| {
            let mut slot = c.borrow_mut();
            if let Some((cached_sig, cached_pages)) = slot.as_ref()
                && *cached_sig == sig
            {
                return std::sync::Arc::clone(cached_pages);
            }
            let built = std::sync::Arc::new(paginate_blocks(
                &word_data.blocks,
                body_h,
                inner_w,
                meta,
                setup,
                zoom,
            ));
            *slot = Some((sig, std::sync::Arc::clone(&built)));
            built
        });
        (cached, sig)
    };
    let total_pages = pages.len().max(1);

    // Tracked changes are found by the words of the lines, not by their numbers: an added
    // paragraph leaves those after it unmarked.
    let (revisions, first_lines) = if word_data.track_changes
        && let Some(base) = word_data.baseline_text.as_deref()
    {
        let (mut flat, mut attrs) = (String::new(), Vec::new());
        let mut first_lines = Vec::with_capacity(word_data.blocks.len());
        let mut line = 0;
        for (i, block) in word_data.blocks.iter().enumerate() {
            if i > 0 {
                flat.push('\n');
            }
            let from = flat.len();
            match block {
                DocBlock::Paragraph { text, .. } => flat.push_str(text),
                other => other.flatten_into(&mut flat, &mut attrs),
            }
            first_lines.push(line);
            line += flat[from..].matches('\n').count() + 1;
        }
        let ctx = ui.ctx().clone();
        let (revisions, _) = wc
            .review_cache
            .get(base, &flat, "", "", move || ctx.request_repaint());
        (revisions, first_lines)
    } else {
        Default::default()
    };

    let ac_opts = crate::engine::autocorrect::global_options().for_document(doc_language);
    let find_low = if !find_query.is_empty() && !find_match_case {
        find_query.to_ascii_lowercase()
    } else {
        String::new()
    };
    let find_hash = if find_query.is_empty() {
        0
    } else {
        fast_hash_bytes(find_query.as_bytes()) ^ (u64::from(find_match_case) << 63)
    };
    let now_time = ui.ctx().input(|i| i.time);
    let dark_now = is_dark();
    let ppp_bits = ui.ctx().pixels_per_point().to_bits();

    let mut table_before: Option<(usize, DocTable)> = None;
    let mut table_to_text: Option<usize> = None;
    let mut picture_before: Option<(usize, String)> = None;
    let mut delete_idx: Option<usize> = None;
    let mut move_req: Option<(usize, isize)> = None;
    let mut add_para_after: Option<usize> = None;
    let mut add_para_before: Option<usize> = None;
    let mut dup_idx: Option<usize> = None;
    let mut toggle_fmt_req: Option<(usize, u8)> = None;
    let mut cut_req: Option<(usize, usize, usize)> = None;
    let mut paste_req: Option<(usize, usize, usize, Vec<DocBlock>)> = None;
    let mut plain_req: Option<usize> = None;
    let mut size_delta_req: Option<(usize, i8)> = None;
    let mut split_req: Option<(usize, usize)> = None;
    let mut merge_prev_req: Option<usize> = None;
    let mut nav_focus_delta: Option<(usize, isize)> = None;
    let mut pending_undo_snap: Option<(usize, String, crate::engine::richtext::AttrRuns)> = None;
    let mut delete_range_req: Option<(usize, usize)> = None;
    let mut bold_range_req: Option<(usize, usize)> = None;
    let mut delete_cross_req: Option<CrossBlockSelection> = None;
    let mut copy_cross_req: Option<CrossBlockSelection> = None;
    let primary_down = ui.input(|i| i.pointer.primary_down());
    if !primary_down {
        wc.drag_origin = None;
    }
    let mut alts = std::mem::take(&mut word_data.alts);
    let mut eq_counter = 0usize;
    let mut line_counter = 0usize;
    let (theme_hdr_rgb, theme_acc_rgb) = word_data.theme.colors();
    let theme_hdr_col =
        Color32::from_rgba_unmultiplied(theme_hdr_rgb[0], theme_hdr_rgb[1], theme_hdr_rgb[2], 255);
    let theme_acc_col =
        Color32::from_rgba_unmultiplied(theme_acc_rgb[0], theme_acc_rgb[1], theme_acc_rgb[2], 255);

    let field = |id| block_edit_id(doc_id, id);
    if super::reach::before(ui.ctx(), wc, word_data, assets, field, read_only) {
        dirty = true;
    }

    // Apply any pending focus+caret jump request (e.g. after Enter-split, Backspace-merge, or Find jump)
    if let Some((target_bi, caret_c)) = wc.focus_block_req.take()
        && let Some(blk) = word_data.blocks.get(target_bi)
    {
        wc.active_block_idx = target_bi;
        wc.active_sel = (caret_c, caret_c);
        let eid = block_edit_id(doc_id, blk.id());
        let mut st = egui::TextEdit::load_state(ui.ctx(), eid).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(caret_c),
        )));
        st.store(ui.ctx(), eid);
        ui.ctx().memory_mut(|m| m.request_focus(eid));
    }

    if let Some((ra, rb)) = wc.block_range_sel {
        let (lo, hi) = (
            ra.min(rb),
            ra.max(rb).min(word_data.blocks.len().saturating_sub(1)),
        );
        Frame::new()
            .fill(fill_soft())
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 4))
            .stroke(Stroke::new(1.0_f32, accent_color().gamma_multiply(0.45)))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::fill(
                            "Selected blocks {}–{}",
                            &[&(lo + 1), &(hi + 1)],
                        ))
                        .size(11.5)
                        .strong()
                        .color(accent_ink()),
                    );
                    if tool_chip(ui, "Copy Range", false).clicked() {
                        let joined: String = word_data.blocks[lo..=hi]
                            .iter()
                            .filter_map(|b| match b {
                                DocBlock::Paragraph { text, .. } => Some(text.as_str()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.ctx().copy_text(joined);
                    }
                    if !read_only && tool_chip(ui, "Bold Range", false).clicked() {
                        bold_range_req = Some((lo, hi));
                    }
                    if !read_only && tool_chip(ui, "Delete Range", false).clicked() {
                        delete_range_req = Some((lo, hi));
                    }
                    if tool_chip(ui, "Clear", false).clicked() {
                        wc.block_range_sel = None;
                    }
                });
            });
        ui.add_space(6.0);
    }

    let mut render_one_page = |ui: &mut Ui,
                               page_idx: usize,
                               slice: &crate::engine::wordcraft::PageSlice,
                               word_data: &mut WordDocumentData,
                               assets: &mut NotebookAssets,
                               wc: &mut WordCraftState| {
        let page_land = !web_or_draft && slice.landscape != setup.landscape;
        let this_inner_w = if page_land && !side_by_side {
            (inner_w * 1.28)
                .min(ui.available_width() - 48.0)
                .max(inner_w)
        } else {
            inner_w
        };
        let this_body_h = if page_land {
            (body_h * 0.74).max(220.0)
        } else {
            body_h
        };
        let hdr_tmpl = setup.header_for_page(page_idx + 1);
        let ftr_tmpl = setup.footer_for_page(page_idx + 1);
        let _ = (has_header, has_footer);

        let page_edge = if is_dark() {
            Color32::from_white_alpha(22)
        } else {
            Color32::from_rgb(210, 210, 214)
        };
        // Millimetres to points, on the paper as this page lies.
        let (mm_w, mm_h) = setup.paper_mm();
        let mm_wide = if page_land == setup.landscape {
            mm_w
        } else {
            mm_h
        };
        let sheet_w = this_inner_w + f32::from(m_left) + f32::from(m_right);
        let scale = sheet_w / mm_wide.max(1.0);
        let page_frame = Frame::new()
            .fill(paper)
            .corner_radius(CornerRadius::same(if web_or_draft { 8 } else { 3 }))
            .stroke(Stroke::new(1.0_f32, page_edge))
            .inner_margin(Margin { left: m_left, right: m_right, top: m_top, bottom: m_bottom })
            .shadow(crate::ui::surfaces::Elevation::Pill.shadow())
            .show(ui, |ui| {
                ui.set_width(this_inner_w);
                if !web_or_draft { ui.set_min_height(this_body_h); }
                // The paper begins a margin above and left of where its words do.
                let origin = ui.max_rect().min - vec2(f32::from(m_left), f32::from(m_top));
                dirty |= floats(ui, word_data, wc, slice, (origin, scale), (read_only, ink), true);

                if !hdr_tmpl.trim().is_empty() {
                    let expanded = setup.expand_with_setup(hdr_tmpl, page_idx + 1, total_pages, doc_title, &today);
                    let (left, center, right) = PageSetup::split_zones(&expanded);
                    let hf_col = ink.gamma_multiply(0.55);
                    let hf_sz = 10.0 * zoom.max(0.8);
                    if left.is_empty() && right.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(center).size(hf_sz).color(hf_col));
                        });
                    } else {
                        ui.columns(3, |cols| {
                            cols[0].with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.label(RichText::new(left).size(hf_sz).color(hf_col));
                            });
                            cols[1].vertical_centered(|ui| {
                                ui.label(RichText::new(center).size(hf_sz).color(hf_col));
                            });
                            cols[2].with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(right).size(hf_sz).color(hf_col));
                            });
                        });
                    }
                    ui.add_space(8.0);
                }

                let mut render_block_list = |ui: &mut Ui,
                                             blk_slices: &[PageBlockSlice],
                                             word_data: &mut WordDocumentData,
                                             assets: &mut NotebookAssets,
                                             wc: &mut WordCraftState| {
                    let ac_col = accent_color();
                    let block_count = word_data.blocks.len();
                    for &bslice in blk_slices {
                        let bi = bslice.block_idx;
                        let _is_active = wc.active_block_idx == bi;
                        let in_range_sel = wc.block_range_sel.is_some_and(|(a, b)| bi >= a.min(b) && bi <= a.max(b));
                        let blk_id = word_data.blocks[bi].id();

                        match &mut word_data.blocks[bi] {
                            // Lies on the page at its own place, drawn with the page.
                            DocBlock::Float(_) => {}
                            DocBlock::Paragraph { text, runs, props, .. } => {
                                if props.space_before_pt > 0.0 {
                                    ui.add_space(props.space_before_pt * zoom.clamp(0.7, 1.5));
                                }
                                let ind_l = (props.indent_left_mm * 3.78 * zoom).clamp(0.0, 140.0);
                                let ind_r = (props.indent_right_mm * 3.78 * zoom).clamp(0.0, 140.0);
                                let eff_align = props.align.unwrap_or(meta.align);
                                let apart = props.line_spacing.unwrap_or(meta.line_spacing);
                                let hl = if props.heading_level > 0 {
                                    props.heading_level
                                } else {
                                    let tr = text.trim_start();
                                    if tr.starts_with("# ") { 1 } else if tr.starts_with("## ") { 2 } else if tr.starts_with("### ") { 3 } else { 0 }
                                };
                                let base_pt = match hl {
                                    1 => meta.default_size_pt as f32 + 7.0,
                                    2 => meta.default_size_pt as f32 + 4.0,
                                    3 => meta.default_size_pt as f32 + 2.0,
                                    4 => meta.default_size_pt as f32 + 12.0,
                                    _ => meta.default_size_pt as f32,
                                };
                                let pt_px = base_pt * 1.333 * zoom;
                                let def_fam = fb.family(meta.default_font, if hl > 0 { BOLD } else { 0 });
                                let base_font = FontId::new(pt_px, def_fam);

                                let show_original = word_data.track_changes && word_data.markup_mode == MarkupMode::Original;
                                let baseline = first_lines.get(bi).and_then(|&line| baseline_paragraph(&revisions, line, text));
                                let show_inline_redlines = baseline.is_some() && word_data.markup_mode == MarkupMode::AllMarkup;

                                // In `AllMarkup`, paint an inline redline diff strip ABOVE the still-editable paragraph!
                                if show_inline_redlines {
                                    let old_s = baseline.as_deref().unwrap_or("");
                                    let mut rjob = egui::text::LayoutJob::default();
                                    let small_f = FontId::proportional((pt_px * 0.78).clamp(10.0, 13.0));
                                    for op in inline_word_diff(old_s, text) {
                                        match op {
                                            InlineDiffOp::Equal(s) => rjob.append(s, 0.0, egui::TextFormat { font_id: small_f.clone(), color: ink.gamma_multiply(0.65), ..Default::default() }),
                                            InlineDiffOp::Delete(s) => rjob.append(s, 0.0, egui::TextFormat { font_id: small_f.clone(), color: ACCENT_DANGER, strikethrough: Stroke::new(1.1_f32, ACCENT_DANGER), ..Default::default() }),
                                            InlineDiffOp::Insert(s) => rjob.append(s, 0.0, egui::TextFormat { font_id: small_f.clone(), color: status_success_text(), underline: Stroke::new(1.1_f32, status_success_text()), ..Default::default() }),
                                        }
                                    }
                                    Frame::new()
                                        .fill(paper.lerp_to_gamma(ACCENT_DANGER, 0.08))
                                        .stroke(Stroke::new(1.0_f32, ACCENT_DANGER.gamma_multiply(0.28)))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(8, 4))
                                        .show(ui, |ui| {
                                            ui.label(rjob);
                                        });
                                }

                                let eid = block_edit_id(doc_id, blk_id);
                                let has_focus_before = ui.ctx().memory(|m| m.has_focus(eid));
                                let selected_before = has_focus_before
                                    .then(|| egui::TextEdit::load_state(ui.ctx(), eid))
                                    .flatten()
                                    .and_then(|st| st.cursor.char_range());
                                // Consume seamless Enter-split, Backspace-merge, and Up/Down cross-block navigation BEFORE TextEdit handles them!
                                if has_focus_before && !read_only {
                                    let cur_range = egui::TextEdit::load_state(ui.ctx(), eid).and_then(|st| st.cursor.char_range());
                                    if let Some(cr) = cur_range && cr.primary.index == cr.secondary.index {
                                        let cpos: usize = cr.primary.index.0;
                                        let p_len = char_len(text);
                                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                                            split_req = Some((bi, cpos));
                                        } else if cpos > 0
                                            && crate::engine::richtext::line_prefix(text).is_some_and(|p| p.1 == cpos)
                                            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace))
                                        {
                                            plain_req = Some(bi);
                                        } else if cpos == 0 && bi > 0 && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)) {
                                            merge_prev_req = Some(bi);
                                        } else if cpos == 0 && bi > 0 && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                                            nav_focus_delta = Some((bi, -1));
                                        } else if cpos >= p_len && bi + 1 < block_count && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                                            nav_focus_delta = Some((bi, 1));
                                        }
                                    }
                                }

                                // Filled in below, once the paragraph's height is known.
                                let shade_shape = ui.painter().add(egui::Shape::Noop);
                                // A line of text is as high as its letters, not as high as a button.
                                let control = std::mem::take(&mut ui.spacing_mut().interact_size.y);
                                let p_frame = ui.horizontal_top(|ui| {
                                    ui.spacing_mut().interact_size.y = control;
                                    if ind_l > 0.5 { ui.add_space(ind_l); }
                                    let avail = (ui.available_width() - ind_r).max(80.0);
                                    ui.allocate_ui_with_layout(Vec2::new(avail, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                                        if show_original {
                                            let orig = baseline.as_deref().unwrap_or(text.as_str());
                                            ui.label(RichText::new(orig).font(base_font.clone()).color(ink));
                                        } else {
                                            let prev_text = text.clone();
                                            let halign = match eff_align { 1 => Align::Center, 2 => Align::RIGHT, _ => Align::LEFT };
                                            let show_inv = wc.show_invisibles;
                                            let active_tab_stop = props.tab_stops.first().copied();
                                            let runs_hash = hash_runs(runs);
                                            let ts_bits = active_tab_stop.map_or(0u32, |t| ((t.pos_mm.round() as u32) << 4) | (t.align as u32) | ((t.leader as u32) << 2));
                                            // A link shows its words, and all of it only while the cursor is in it.
                                            let marks = if show_inv { Vec::new() } else { marks_in(text) };
                                            let caret = has_focus_before.then_some(wc.active_sel);
                                            let open_mark = marks.iter().position(|m| caret.is_some_and(|(a, b)| a < m.all.end && b > m.all.start));
                                            let flags_packed = ((eff_align as u32)
                                                | ((hl as u32) << 4)
                                                | ((show_inv as u32) << 8)
                                                | ((dark_now as u32) << 9)
                                                | ((meta.default_size_pt as u32) << 18)
                                                | ((meta.paper as u32) << 24)
                                                | ((word_data.theme as u32) << 27))
                                                ^ ts_bits.rotate_left(13)
                                                ^ props.first_line_mm.to_bits().rotate_left(17)
                                                ^ (meta.default_font as u32).wrapping_mul(0x9E37_79B1)
                                                ^ apart.to_bits().rotate_left(7)
                                                ^ open_mark.map_or(0, |m| (m as u32 + 1).wrapping_mul(0x85EB_CA6B));

                                            let marked_len = text.len();
                                            let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_w: f32| -> std::sync::Arc<egui::Galley> {
                                                let s = buf.as_str();
                                                let gkey = ParaGalleyKey {
                                                    blk_id,
                                                    text_hash: fast_hash_bytes(s.as_bytes()),
                                                    text_len: s.len(),
                                                    runs_hash,
                                                    wrap_bits: wrap_w.to_bits(),
                                                    zoom_bits: zoom.to_bits(),
                                                    ppp_bits,
                                                    fb_rev: fb.rev,
                                                    find_hash,
                                                    flags_packed,
                                                };
                                                thread_local! {
                                                    static GALLEY_CACHE: std::cell::RefCell<(u64, rustc_hash::FxHashMap<ParaGalleyKey, std::sync::Arc<egui::Galley>>)> =
                                                        std::cell::RefCell::new((0, rustc_hash::FxHashMap::default()));
                                                }
                                                let flow_ep = FLOW_CACHE_EPOCH.load(std::sync::atomic::Ordering::Relaxed);
                                                if let Some(hit) = GALLEY_CACHE.with(|c| {
                                                    let mut g = c.borrow_mut();
                                                    if g.0 != flow_ep {
                                                        g.1.clear();
                                                        g.0 = flow_ep;
                                                    }
                                                    g.1.get(&gkey).cloned()
                                                }) {
                                                    return hit;
                                                }
                                                let mut job = egui::text::LayoutJob::default();
                                                // What is written must not move about while one types.
                                                job.even_rows = false;
                                                job.wrap.max_width = wrap_w.min(avail);
                                                job.halign = halign;
                                                job.justify = eff_align == 3;
                                                let make_fmt = |st: CharStyle, m_on: bool| -> egui::TextFormat {
                                                    let eff_font = if st.font == 0 { meta.default_font } else { st.font };
                                                    let eff_flags = if hl > 0 { st.flags | BOLD } else { st.flags };
                                                    let eff_sz = st.points().map_or(pt_px, |pt| pt * 1.333 * zoom);
                                                    let script = st.has(SUPER) || st.has(SUB);
                                                    let fpx = eff_sz * if script { 0.68 } else { 1.0 };
                                                    let fam = fb.family(eff_font, eff_flags);
                                                    let col = if st.color != 0 {
                                                        let c = u32_rgb(word_data.theme.tint(st.color));
                                                        Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 255)
                                                    } else if hl > 0 && meta.paper != 2 {
                                                        theme_hdr_col
                                                    } else {
                                                        ink
                                                    };
                                                    let col = if st.fx & HIDDEN != 0 { col.gamma_multiply(0.45) } else { col };
                                                    let bg = if m_on {
                                                        ac_col.gamma_multiply(0.32)
                                                    } else if st.bg != 0 {
                                                        let c = u32_rgb(st.bg);
                                                        Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 160)
                                                    } else {
                                                        Color32::TRANSPARENT
                                                    };
                                                    let line_s = Stroke::new((fpx / 14.0).max(1.0), col);
                                                    egui::TextFormat {
                                                        font_id: FontId::new(fpx, fam),
                                                        color: col,
                                                        background: bg,
                                                        italics: st.has(ITALIC) && !fb.is_loaded(eff_font),
                                                        underline: if st.line_below() == Some(0) { line_s } else { Stroke::NONE },
                                                        strikethrough: if st.has(STRIKE) && st.fx & DOUBLE_STRIKE == 0 { line_s } else { Stroke::NONE },
                                                        line_height: if (apart - 1.0).abs() < 0.08 {
                                                            None
                                                        } else {
                                                            Some(eff_sz * 1.12 * apart)
                                                        },
                                                        extra_letter_spacing: st.spacing as f32 / 10.0 * 1.333 * zoom,
                                                        valign: if st.has(SUPER) { Align::TOP } else if st.has(SUB) { Align::BOTTOM } else { Align::Center },
                                                        ..Default::default()
                                                    }
                                                };
                                                let append_seg = |job: &mut egui::text::LayoutJob, seg: &str, fmt: egui::TextFormat, st: CharStyle| {
                                                    if st.fx & CAPS != 0 {
                                                        let caps: String = seg.chars().map(|c| crate::engine::richtext::small_cap(c).unwrap_or(c)).collect();
                                                        job.append(&caps, 0.0, fmt);
                                                        return;
                                                    }
                                                    let small_caps = st.has(crate::engine::richtext::SMALL_CAPS);
                                                    if small_caps {
                                                        for (small, part) in crate::engine::richtext::small_cap_parts(seg) {
                                                            let mut fmt = fmt.clone();
                                                            if small {
                                                                fmt.font_id.size *= crate::engine::richtext::SMALL_CAP;
                                                                fmt.valign = Align::BOTTOM;
                                                            }
                                                            job.append(&part, 0.0, fmt);
                                                        }
                                                        return;
                                                    }
                                                    if show_inv && seg.contains([' ', '\t']) {
                                                        let display = seg.replace(' ', "·").replace('\t', "→");
                                                        job.append(&display, 0.0, fmt);
                                                    } else {
                                                        job.append(seg, 0.0, fmt);
                                                    }
                                                };
                                                if s.is_empty() {
                                                    job.append("", 0.0, egui::TextFormat { font_id: base_font.clone(), color: ink, line_height: Some(pt_px * 1.26 * apart), ..Default::default() });
                                                } else if find_query.is_empty() && marks.is_empty() {
                                                    // Zero-allocation fast path: stream RLE runs directly as `&str` slices (no `decode_runs`, no `Vec<char>`, no per-run `String`!)
                                                    if runs.is_empty() {
                                                        append_seg(&mut job, s, make_fmt(CharStyle::default(), false), CharStyle::default());
                                                    } else {
                                                        let mut ci = s.char_indices();
                                                        let mut cur_byte = 0usize;
                                                        for &(count, st) in runs.iter() {
                                                            if count == 0 || cur_byte >= s.len() {
                                                                continue;
                                                            }
                                                            let mut end_byte = s.len();
                                                            let mut taken = 0u32;
                                                            for (b, ch) in ci.by_ref() {
                                                                taken += 1;
                                                                if taken == count {
                                                                    end_byte = b + ch.len_utf8();
                                                                    break;
                                                                }
                                                            }
                                                            if end_byte > cur_byte {
                                                                append_seg(&mut job, &s[cur_byte..end_byte], make_fmt(st, false), st);
                                                                cur_byte = end_byte;
                                                            }
                                                        }
                                                        if cur_byte < s.len() {
                                                            append_seg(&mut job, &s[cur_byte..], make_fmt(CharStyle::default(), false), CharStyle::default());
                                                        }
                                                    }
                                                } else {
                                                    let n_chars = char_len(s);
                                                    let decoded = decode_runs(runs, n_chars);
                                                    let q_len = find_query.chars().count();
                                                    let mut match_mask = vec![false; n_chars];
                                                    if find_query.is_empty() {
                                                    } else if find_match_case {
                                                        for (b_idx, _) in s.match_indices(find_query) {
                                                            let c0 = s[..b_idx].chars().count();
                                                            for m in match_mask.iter_mut().skip(c0).take(q_len) { *m = true; }
                                                        }
                                                    } else {
                                                        let low = s.to_ascii_lowercase();
                                                        for (b_idx, _) in low.match_indices(&find_low) {
                                                            let c0 = low[..b_idx].chars().count();
                                                            for m in match_mask.iter_mut().skip(c0).take(q_len) { *m = true; }
                                                        }
                                                    }
                                                    let mut kinds = vec![0u8; n_chars];
                                                    if s.len() == marked_len {
                                                        for (i, m) in marks.iter().enumerate() {
                                                            let shown = if m.address.is_empty() { NOTE } else { LINK };
                                                            if open_mark != Some(i) {
                                                                kinds[m.all.clone()].fill(UNSEEN);
                                                            }
                                                            kinds[m.shown.clone()].fill(if open_mark == Some(i) && shown == NOTE { 0 } else { shown });
                                                        }
                                                    }
                                                    let char_bytes: Vec<usize> = s.char_indices().map(|(b, _)| b).chain(std::iter::once(s.len())).collect();
                                                    let mut i = 0usize;
                                                    while i < n_chars {
                                                        let st = decoded.get(i).copied().unwrap_or_default();
                                                        let (m_on, kind) = (match_mask[i], kinds[i]);
                                                        let mut j = i + 1;
                                                        while j < n_chars && decoded.get(j).copied().unwrap_or_default() == st && match_mask[j] == m_on && kinds[j] == kind {
                                                            j += 1;
                                                        }
                                                        let mut fmt = make_fmt(st, m_on);
                                                        match kind {
                                                            UNSEEN => {
                                                                fmt = egui::TextFormat { font_id: FontId::new(0.01, fmt.font_id.family), color: Color32::TRANSPARENT, ..Default::default() };
                                                            }
                                                            LINK => {
                                                                if st.color == 0 { fmt.color = theme_acc_col; }
                                                                fmt.underline = Stroke::new((fmt.font_id.size / 14.0).max(1.0), fmt.color);
                                                            }
                                                            NOTE => {
                                                                fmt.font_id.size *= 0.68;
                                                                fmt.valign = Align::TOP;
                                                            }
                                                            _ => {}
                                                        }
                                                        append_seg(&mut job, &s[char_bytes[i]..char_bytes[j]], fmt, if kind == UNSEEN { CharStyle::default() } else { st });
                                                        i = j;
                                                    }
                                                }
                                                if show_inv {
                                                    job.append(" ¶", 0.0, egui::TextFormat { font_id: base_font.clone(), color: ac_col.gamma_multiply(0.55), ..Default::default() });
                                                }
                                                let first_px = (props.first_line_mm * 3.78 * zoom).clamp(-100.0, 100.0);
                                                if first_px > 0.5 {
                                                    if let Some(sec) = job.sections.first_mut() {
                                                        sec.leading_space = first_px;
                                                    }
                                                } else if first_px < -0.5 {
                                                    let hang = (-first_px).min(avail * 0.45);
                                                    for sec in &mut job.sections {
                                                        sec.wrap_indent = hang;
                                                    }
                                                }
                                                let g = ui.fonts_mut(|f| f.layout_job(job));
                                                GALLEY_CACHE.with(|c| {
                                                    let mut guard = c.borrow_mut();
                                                    let m = &mut guard.1;
                                                    if m.len() >= 2048 {
                                                        let victims: Vec<_> = m.keys().take(512).cloned().collect();
                                                        for k in victims {
                                                            m.remove(&k);
                                                        }
                                                    }
                                                    m.insert(gkey, std::sync::Arc::clone(&g));
                                                });
                                                g
                                            };

                                            // Mid-paragraph page split without duplicating lines:
                                            // When unfocused, both Page 1 (0..l1) and continuation pages (l0..l1) paint rich clipped slices of the cached galley;
                                            // clicking any slice focuses the live TextEdit on Page 1 cleanly!
                                            if let Some((l0, l1)) = bslice.line_range {
                                                if l0 > 0 {
                                                    if has_focus_before {
                                                        ui.label(RichText::new(crate::i18n::say("↳ editing full paragraph on previous page…")).size(9.5).italics().color(text_muted()));
                                                    } else {
                                                        let full_g = layouter(ui, &*text, avail);
                                                        let end_r = l1.min(full_g.rows.len());
                                                        if l0 < end_r {
                                                            let y0 = full_g.rows[l0].rect().top();
                                                            let y1 = full_g.rows[end_r - 1].rect().bottom();
                                                            let h = (y1 - y0).max(16.0);
                                                            ui.label(RichText::new(crate::i18n::say("↳ continued from previous page")).size(9.5).italics().color(text_muted()));
                                                            let (clip_r, resp) = ui.allocate_exact_size(vec2(avail, h), Sense::click());
                                                            ui.painter().with_clip_rect(clip_r).galley(pos2(clip_r.left(), clip_r.top() - y0), full_g, ink);
                                                            if resp.clicked() {
                                                                wc.focus_block_req = Some((bi, char_len(text)));
                                                            }
                                                        }
                                                    }
                                                    return;
                                                } else if !has_focus_before {
                                                    let full_g = layouter(ui, &*text, avail);
                                                    let end_r = l1.min(full_g.rows.len());
                                                    if end_r > 0 && end_r < full_g.rows.len() {
                                                        let h = full_g.rows[end_r - 1].rect().bottom().max(16.0);
                                                        let (clip_r, resp) = ui.allocate_exact_size(vec2(avail, h), Sense::click());
                                                        ui.painter().with_clip_rect(clip_r).galley(clip_r.min, full_g, ink);
                                                        if resp.clicked() {
                                                            wc.focus_block_req = Some((bi, 0));
                                                        }
                                                        return;
                                                    }
                                                }
                                            }
                                            crate::ui::carets::before(ui, eid, text);
                                            // What may only be read can still be selected and copied.
                                            let mut frozen;
                                            let words: &mut dyn egui::TextBuffer = if read_only {
                                                frozen = text.as_str();
                                                &mut frozen
                                            } else {
                                                &mut *text
                                            };
                                            let mut out = egui::TextEdit::multiline(words)
                                                .id(eid)
                                                .frame(egui::Frame::NONE)
                                                .layouter(&mut layouter)
                                                .desired_width(avail)
                                                .desired_rows(1).align(egui::Align2::LEFT_CENTER)
                                                .hint_text(if bi == 0 { crate::i18n::say("Start writing…") } else { "" })
                                                .show(ui);
                                            super::reach::during(ui, wc, bi, eid, selected_before, (&out.galley, out.galley_pos));
                                            let many = (!read_only).then(|| crate::ui::carets::after(ui, eid, text, out.galley_pos, &out.galley)).flatten();

                                            // Paint crisp ruler tab-stop leaders (Dots / Dashes / Underscore) directly across each `\t` span with zero caret drift!
                                            if let Some(ts) = active_tab_stop
                                                && ts.leader != TabLeader::None
                                                && !wc.show_invisibles
                                                && text.contains('\t')
                                            {
                                                let off = out.galley_pos.to_vec2();
                                                let ldr_col = ink.gamma_multiply(0.42);
                                                for (cidx, ch) in text.chars().enumerate() {
                                                    if ch == '\t' {
                                                        let ra = out.galley.pos_from_cursor(egui::text::CCursor::new(cidx)).translate(off);
                                                        let rb = out.galley.pos_from_cursor(egui::text::CCursor::new(cidx + 1)).translate(off);
                                                        let x0 = ra.left() + 2.0;
                                                        let x1 = rb.left() - 2.0;
                                                        let y = ra.bottom() - 3.5;
                                                        if x1 > x0 + 4.0 && (ra.bottom() - rb.bottom()).abs() < 6.0 {
                                                            match ts.leader {
                                                                TabLeader::Dots => {
                                                                    let mut x = x0;
                                                                    while x < x1 {
                                                                        ui.painter().circle_filled(pos2(x, y), 0.9, ldr_col);
                                                                        x += 4.0;
                                                                    }
                                                                }
                                                                TabLeader::Dashes => {
                                                                    let mut x = x0;
                                                                    while x + 3.0 < x1 {
                                                                        ui.painter().line_segment([pos2(x, y), pos2((x + 3.5).min(x1), y)], Stroke::new(1.0_f32, ldr_col));
                                                                        x += 6.0;
                                                                    }
                                                                }
                                                                TabLeader::Underscore => {
                                                                    ui.painter().line_segment([pos2(x0, y + 1.5), pos2(x1, y + 1.5)], Stroke::new(1.0_f32, ldr_col));
                                                                }
                                                                TabLeader::None => {}
                                                            }
                                                        }
                                                    }
                                                }
                                            }

                                            if let Some(ptr) = ui.ctx().pointer_latest_pos() && out.response.rect.expand(4.0).contains(ptr) {
                                                let c_at_ptr: usize = out.galley.cursor_from_pos(ptr - out.galley_pos).index.0;
                                                if ui.input(|i| i.pointer.primary_pressed()) {
                                                    wc.drag_origin = Some((bi, c_at_ptr));
                                                    wc.cross_sel = None;
                                                } else if primary_down
                                                    && let Some((ob, oc)) = wc.drag_origin
                                                {
                                                    // Back in the first paragraph its own text field selects.
                                                    wc.cross_sel = (ob != bi).then_some(CrossBlockSelection {
                                                        anchor_block: ob,
                                                        anchor_char: oc,
                                                        focus_block: bi,
                                                        focus_char: c_at_ptr,
                                                    });
                                                }
                                            }
                                            if let Some(cs) = wc.cross_sel.filter(|c| c.spans_multiple_blocks()) {
                                                let ((b0, c0), (b1, c1)) = cs.ordered();
                                                if bi >= b0 && bi <= b1 {
                                                    let plen = char_len(text);
                                                    let sa = if bi == b0 { c0.min(plen) } else { 0 };
                                                    let sb = if bi == b1 { c1.min(plen) } else { plen };
                                                    if sa < sb {
                                                            for r in range_rects(&out.galley, out.galley_pos, sa, sb) {
                                                                ui.painter().rect_filled(r, CornerRadius::same(2), ac_col.gamma_multiply(0.24));
                                                            }
                                                    }
                                                }
                                            }

                                            for c in word_data.comments.iter().filter(|c| !c.resolved && c.block_id == blk_id) {
                                                if let Some(r) = wc.comment_places.get(c.id) {
                                                    for r in range_rects(&out.galley, out.galley_pos, r.start, r.end) {
                                                        ui.painter().rect_filled(r, CornerRadius::same(2), ac_col.gamma_multiply(0.14));
                                                    }
                                                }
                                            }
                                            if !marks.is_empty()
                                                && out.response.hovered()
                                                && let Some(ptr) = ui.ctx().pointer_latest_pos()
                                            {
                                                let c = out.galley.cursor_from_pos(ptr - out.galley_pos).index.0;
                                                let link = marks.iter().find(|m| !m.address.is_empty() && m.shown.contains(&c));
                                                if let Some(m) = link {
                                                    if ui.input(|i| i.modifiers.command) {
                                                        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
                                                        if out.response.clicked() {
                                                            crate::ui::cloud_page::safe_open_url(ui.ctx(), &m.address);
                                                        }
                                                    }
                                                    let hovered = egui::Response::clone(&out.response);
 hovered.on_hover_text(crate::i18n::fill("{}\nCtrl+click to open", &[&m.address]));
                                                }
                                            }

                                            if out.response.clicked() && ui.input(|i| i.modifiers.shift) {
                                                wc.block_range_sel = Some((wc.active_block_idx, bi));
                                            }
                                            if out.response.has_focus() || out.response.clicked() {
                                                if wc.active_block_idx != bi {
                                                    if !ui.input(|i| i.modifiers.shift) {
                                                        wc.block_range_sel = None;
                                                    }
                                                    wc.active_block_idx = bi;
                                                    wc.typing_style = None;
                                                }
                                                if let Some(cr) = out.cursor_range {
                                                    let a: usize = cr.primary.index.0;
                                                    let b: usize = cr.secondary.index.0;
                                                    if (a.min(b), a.max(b)) != wc.active_sel && !out.response.changed() {
                                                        wc.typing_style = None;
                                                    }
                                                    wc.active_sel = (a.min(b), a.max(b));
                                                }
                                            }
                                            if !read_only {
                                                crate::ui::widgets::clean_context_menu(&out.response, ("wc_ctx", bi), |ui| {
                                                    ui.set_min_width(236.0);
                                                    // Authentic Microsoft Word Floating Mini-Toolbar strip (B / I / U / S + Comment + Duplicate)
                                                    let bar_stroke = if is_dark() {
                                                        Color32::from_white_alpha(16)
                                                    } else {
                                                        Color32::from_black_alpha(16)
                                                    };
                                                    egui::Frame::new()
                                                        .fill(fill_soft())
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(Margin::symmetric(4, 4))
                                                        .stroke(Stroke::new(1.0_f32, bar_stroke))
                                                        .show(ui, |ui| {
                                                            ui.horizontal(|ui| {
                                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                                for (lbl, flag, tip, kind) in [
                                                                    ("B", BOLD, crate::i18n::say("Bold (Ctrl+B)"), 0u8),
                                                                    ("I", ITALIC, crate::i18n::say("Italic (Ctrl+I)"), 1u8),
                                                                    ("U", UNDERLINE, crate::i18n::say("Underline (Ctrl+U)"), 2u8),
                                                                    ("S", STRIKE, crate::i18n::say("Strikethrough"), 3u8),
                                                                ] {
                                                                    let rt = match kind {
                                                                        0 => RichText::new(lbl).strong().size(12.0),
                                                                        1 => RichText::new(lbl).italics().size(12.0),
                                                                        2 => RichText::new(lbl).underline().size(12.0),
                                                                        _ => RichText::new(lbl).strikethrough().size(12.0),
                                                                    };
                                                                    if ui.add(
                                                                        egui::Button::new(rt)
                                                                            .fill(fill_control())
                                                                            .stroke(Stroke::NONE)
                                                                            .min_size(Vec2::splat(26.0))
                                                                            .corner_radius(CornerRadius::same(4))
                                                                    ).tip(tip).clicked() {
                                                                        toggle_fmt_req = Some((bi, flag));
                                                                        ui.close();
                                                                    }
                                                                }
                                                                ui.add_space(2.0);
                                                                if ui.add(
                                                                    egui::Button::new(RichText::new("A-").size(10.5).strong())
                                                                        .fill(fill_control())
                                                                        .stroke(Stroke::NONE)
                                                                        .min_size(Vec2::splat(26.0))
                                                                        .corner_radius(CornerRadius::same(4))
                                                                ).tip("Decrease Font Size").clicked() {
                                                                    size_delta_req = Some((bi, -2));
                                                                    ui.close();
                                                                }
                                                                if ui.add(
                                                                    egui::Button::new(RichText::new("A+").size(10.5).strong())
                                                                        .fill(fill_control())
                                                                        .stroke(Stroke::NONE)
                                                                        .min_size(Vec2::splat(26.0))
                                                                        .corner_radius(CornerRadius::same(4))
                                                                ).tip("Increase Font Size").clicked() {
                                                                    size_delta_req = Some((bi, 2));
                                                                    ui.close();
                                                                }
                                                                ui.add_space(2.0);
                                                                if crate::ui::icons::dark_icon_button(ui, IconKind::StickyNote, false, crate::i18n::say("New Comment"), 26.0).clicked() {
                                                                    wc.active_block_idx = bi;
                                                                    wc.drawer = WordDrawer::Comments;
                                                                    ui.close();
                                                                }
                                                                if crate::ui::icons::dark_icon_button(ui, IconKind::Duplicate, false, crate::i18n::say("Duplicate Paragraph"), 26.0).clicked() {
                                                                    dup_idx = Some(bi);
                                                                    ui.close();
                                                                }
                                                            });
                                                        });
                                                    ui.add_space(4.0);
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::Cut, "Cut", "Ctrl+X", false).clicked() {
                                                        if let Some(cs) = wc.cross_sel {
                                                            copy_cross_req = Some(cs);
                                                            delete_cross_req = (!read_only).then_some(cs);
                                                            ui.close();
                                                            return;
                                                        }
                                                        let (a, b) = wc.active_sel;
                                                        let chars: Vec<char> = text.chars().collect();
                                                        let (lo, hi) = if a < b && b <= chars.len() { (a, b) } else { (0, chars.len()) };
                                                        let cut_s: String = chars[lo..hi].iter().collect();
                                                        drop(cut_s);
                                                            copy_cross_req = Some(within(bi, lo, hi));
                                                        if lo < hi {
                                                            cut_req = Some((bi, lo, hi));
                                                        }
                                                        ui.close();
                                                    }
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::Copy, "Copy", "Ctrl+C", false).clicked() {
                                                        if wc.cross_sel.is_some() {
                                                            copy_cross_req = wc.cross_sel;
                                                            ui.close();
                                                            return;
                                                        }
                                                        let (a, b) = wc.active_sel;
                                                        let n = char_len(text);
                                                        let (a, b) = if a < b && b <= n { (a, b) } else { (0, n) };
                                                        copy_cross_req = Some(within(bi, a, b));
                                                        ui.close();
                                                    }
                                                    ui.horizontal(|ui| {
                                                        ui.add_space(10.0);
                                                        ui.label(RichText::new(crate::i18n::say("Paste Options:")).size(11.5).color(text_muted()));
                                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            if crate::ui::icons::dark_icon_button(ui, IconKind::TextBox, false, crate::i18n::say("Keep Text Only (Ctrl+Shift+V)"), 24.0).clicked() {
                                                                if let Ok(mut cb) = arboard::Clipboard::new()
                                                                    && let Ok(clip) = cb.get_text()
                                                                    && !clip.is_empty()
                                                                {
                                                                    let (a, b) = wc.active_sel;
                                                                    let plen = char_len(text);
                                                                    let (lo, hi) = if a <= b && b <= plen { (a, b) } else { (plen, plen) };
                                                                    let look = style_at(runs, lo.saturating_sub(1));
                                                                    paste_req = Some((bi, lo, hi, plain_piece(&clip, look)));
                                                                }
                                                                ui.close();
                                                            }
                                                            if crate::ui::icons::dark_icon_button(ui, IconKind::Paste, false, crate::i18n::say("Keep Source Formatting (Ctrl+V)"), 24.0).clicked() {
                                                                if let Ok(mut cb) = arboard::Clipboard::new()
                                                                    && let Ok(clip) = cb.get_text()
                                                                    && !clip.is_empty()
                                                                {
                                                                    let (a, b) = wc.active_sel;
                                                                    let plen = char_len(text);
                                                                    let (lo, hi) = if a <= b && b <= plen { (a, b) } else { (plen, plen) };
                                                                    let look = style_at(runs, lo.saturating_sub(1));
                                                                    paste_req = Some((bi, lo, hi, super::clip::pasted(&clip, look, assets)));
                                                                }
                                                                ui.close();
                                                            }
                                                        });
                                                    });
                                                    crate::ui::widgets::menu_divider(ui);
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::StickyNote, "New Comment", "", false).clicked() {
                                                        wc.active_block_idx = bi;
                                                        wc.drawer = WordDrawer::Comments;
                                                        ui.close();
                                                    }
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::Plus, "Insert Paragraph Above", "", false).clicked() {
                                                        add_para_before = Some(bi);
                                                        ui.close();
                                                    }
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::Plus, "Insert Paragraph Below", "", false).clicked() {
                                                        add_para_after = Some(bi);
                                                        ui.close();
                                                    }
                                                    if bi > 0 && crate::ui::widgets::cmd_row_shortcut(ui, IconKind::ChevronUp, "Move Paragraph Up", "", false).clicked() {
                                                        move_req = Some((bi, -1));
                                                        ui.close();
                                                    }
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::ChevronDown, "Move Paragraph Down", "", false).clicked() {
                                                        move_req = Some((bi, 1));
                                                        ui.close();
                                                    }
                                                    crate::ui::widgets::menu_divider(ui);
                                                    if crate::ui::widgets::cmd_row_shortcut(ui, IconKind::Trash, "Delete Paragraph", "Del", true).clicked() {
                                                        delete_idx = Some(bi);
                                                        ui.close();
                                                    }
                                                });
                                            }
                                            if setup.line_numbers {
                                                use core::fmt::Write as _;
                                                let ln_col = ink.gamma_multiply(0.38);
                                                let ln_font = FontId::monospace(9.0 * zoom.max(0.8));
                                                for row in &out.galley.rows {
                                                    line_counter += 1;
                                                    let mut lbuf = crate::ui::kit_widgets::StackStr::<16>::new();
                                                    let _ = write!(lbuf, "{line_counter}");
                                                    let y = out.galley_pos.y + row.rect().center().y;
                                                    ui.painter().text(pos2(out.galley_pos.x - 10.0, y), Align2::RIGHT_CENTER, lbuf.as_str(), ln_font.clone(), ln_col);
                                                }
                                            }
                                            // Memoized per-paragraph wavy proofreading underlines (0 work on unchanged frames!)
                                            if ac_opts.enabled
                                                && !text.trim().is_empty()
                                                && !show_inv
                                                && !crate::engine::wordcraft::WordDocumentData::is_listing(text)
                                            {
                                                thread_local! {
                                                    static BLK_AC: std::cell::RefCell<(u64, AutocorrectPipeline, rustc_hash::FxHashMap<(u32, u64, crate::engine::autocorrect::CheckOptions), Vec<TextFix>>)> =
                                                        std::cell::RefCell::new((0, AutocorrectPipeline::default(), rustc_hash::FxHashMap::default()));
                                                }
                                                let flow_ep = FLOW_CACHE_EPOCH.load(std::sync::atomic::Ordering::Relaxed);
                                                let fp = AutocorrectPipeline::fingerprint(text);
                                                let fixes = BLK_AC.with(|c| {
                                                    let mut g = c.borrow_mut();
                                                    if g.0 != flow_ep {
                                                        g.2.clear();
                                                        g.0 = flow_ep;
                                                    }
                                                    let key = (blk_id, fp, ac_opts);
                                                    if let Some(cached) = g.2.get(&key) {
                                                        cached.clone()
                                                    } else {
                                                        g.1.options = ac_opts;
                                                        let f = g.1.check(text);
                                                        if g.2.len() >= 2048 {
                                                            let victims: Vec<_> = g.2.keys().take(512).copied().collect();
                                                            for k in victims {
                                                                g.2.remove(&k);
                                                            }
                                                        }
                                                        g.2.insert(key, f.clone());
                                                        f
                                                    }
                                                });
                                                paint_wavy_underlines(ui.painter(), &out.galley, out.galley_pos, text, &fixes);
                                            }
                                            if runs.iter().any(|r| r.1.fx != 0) {
                                                let tint = |c| {
                                                    let c = u32_rgb(word_data.theme.tint(c));
                                                    Color32::from_rgb(c[0], c[1], c[2])
                                                };
                                                paint_letter_effects(ui.painter(), &out.galley, out.galley_pos, runs, ink, tint);
                                            }
                                            if out.response.changed() {
                                                // Record deferred Undo snapshot (zero E0502 borrow conflict with &mut word_data.blocks[bi]!)
                                                if (now_time - wc.last_type_snap_t > 0.7 || wc.block_undo.is_empty()) && pending_undo_snap.is_none() {
                                                    pending_undo_snap = Some((bi, prev_text.clone(), runs.clone()));
                                                    wc.last_type_snap_t = now_time;
                                                }
                                                let mut attrs_mut = decode_runs(runs, char_len(&prev_text));
                                                if let Some(edits) = &many {
                                                    // What stands between two carets keeps its look.
                                                    for (r, n) in edits.iter().rev() {
                                                        let look = attrs_mut.get(if r.is_empty() { r.start.saturating_sub(1) } else { r.start });
                                                        let look = look.copied().unwrap_or_default();
                                                        attrs_mut.splice(r.clone(), std::iter::repeat_n(look, *n));
                                                    }
                                                } else {
                                                    sync_attrs(&prev_text, text, &mut attrs_mut, wc.typing_style);
                                                }
                                                // Caret-safe local AutoFormat (only replaces punctuation immediately before caret & shifts CCursor!)
                                                if wc.smart_autoformat
                                                    && many.is_none()
                                                    && let Some(cr) = out.cursor_range
                                                    && cr.primary.index == cr.secondary.index
                                                {
                                                    let caret: usize = cr.primary.index.0;
                                                    if caret > 0 {
                                                        let c_byte = text.char_indices().nth(caret).map(|(b, _)| b).unwrap_or(text.len());
                                                        let just = &text[..c_byte];
                                                        let repl: Option<(usize, &str)> = if just.ends_with("---") { Some((3, "\u{2014}")) }
                                                        else if just.ends_with("...") { Some((3, "\u{2026}")) }
                                                        else if just.ends_with("(c)") || just.ends_with("(C)") { Some((3, "\u{00A9}")) }
                                                        else if just.ends_with("(r)") || just.ends_with("(R)") { Some((3, "\u{00AE}")) }
                                                        else if just.ends_with("(tm)") || just.ends_with("(TM)") { Some((4, "\u{2122}")) }
                                                        else if let Some(last_c) = just.chars().next_back().filter(|c| *c == '"' || *c == '\'') {
                                                            let prev_c = just[..just.len() - last_c.len_utf8()].chars().next_back();
                                                            crate::engine::wordcraft::smart_quote(prev_c, last_c).map(|q| (1, q))
                                                        } else { None };
                                                        if let Some((del_c, ins_s)) = repl && caret >= del_c {
                                                            let start_c = caret - del_c;
                                                            let st = attrs_mut.get(start_c).copied().unwrap_or_default();
                                                            crate::engine::richtext::replace_range(text, &mut attrs_mut, start_c, caret, ins_s, st);
                                                            let new_c = start_c + char_len(ins_s);
                                                            out.state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(new_c))));
                                                            out.state.clone().store(ui.ctx(), eid);
                                                            wc.active_sel = (new_c, new_c);
                                                        }
                                                    }
                                                }
                                                *runs = encode_runs(&attrs_mut);
                                                dirty = true;
                                            }
                                        }
                                    });
                                });

                                ui.spacing_mut().interact_size.y = control;
                                let pr = p_frame.response.rect;
                                if props.shade != 0 || props.borders != 0 {
                                    let mut box_r = pr.expand2(Vec2::new(4.0, 2.0));
                                    box_r.min.x += ind_l;
                                    if props.shade != 0 {
                                        let [r, g, b] = u32_rgb(props.shade);
                                        ui.painter().set(
                                            shade_shape,
                                            egui::Shape::rect_filled(box_r, CornerRadius::ZERO, Color32::from_rgb(r, g, b)),
                                        );
                                    }
                                    let line = Stroke::new(1.0_f32, ink.gamma_multiply(0.7));
                                    if props.borders & 1 != 0 { ui.painter().hline(box_r.x_range(), box_r.top(), line); }
                                    if props.borders & 2 != 0 { ui.painter().hline(box_r.x_range(), box_r.bottom(), line); }
                                    if props.borders & 4 != 0 { ui.painter().vline(box_r.left(), box_r.y_range(), line); }
                                    if props.borders & 8 != 0 { ui.painter().vline(box_r.right(), box_r.y_range(), line); }
                                }
                                if in_range_sel {
                                    ui.painter().rect_filled(pr.expand2(vec2(4.0, 1.0)), CornerRadius::same(4), ac_col.gamma_multiply(0.14));
                                }
                                if props.quote_bar {
                                    ui.painter().line_segment([pos2(pr.left() + ind_l - 6.0, pr.top() + 2.0), pos2(pr.left() + ind_l - 6.0, pr.bottom() - 2.0)], Stroke::new(3.0_f32, theme_acc_col));
                                }
                                if baseline.is_some() && word_data.markup_mode != MarkupMode::NoMarkup {
                                    ui.painter().line_segment([pos2(pr.left() - 8.0, pr.top()), pos2(pr.left() - 8.0, pr.bottom())], Stroke::new(2.4_f32, ACCENT_DANGER));
                                }
                                if let Some(c) = word_data.comments.iter().find(|c| !c.resolved && c.block_id == blk_id) {
                                    let badge = Rect::from_center_size(pos2(pr.right() + 10.0, pr.center().y), vec2(18.0, 18.0));
                                    let r = ui.interact(badge, ui.scope_id().with(("wc_bm_c", c.id)), Sense::click());
                                    ui.painter().rect_filled(badge, CornerRadius::same(4), ac_col);
                                    let mut cid = crate::ui::kit_widgets::StackStr::<16>::new();
                                    let _ = core::fmt::Write::write_fmt(&mut cid, format_args!("{}", c.id));
                                    ui.painter().text(badge.center(), Align2::CENTER_CENTER, cid.as_str(), FontId::monospace(9.5), Color32::WHITE);
                                    if r.tip(format!("{}: {}", c.author, c.body)).clicked() { wc.drawer = WordDrawer::Comments; }
                                }
                                ui.add_space(props.space_after_pt.unwrap_or(setup.para_after_pt).clamp(2.0, 36.0) * 0.65);
                            }
                            DocBlock::Table(tbl) => {
                                let mut whole = Whole::Keep;
                                let letters = Letters {
                                    fonts: fb,
                                    font: meta.default_font,
                                    size_pt: (f32::from(meta.default_size_pt) - 1.0).max(7.0),
                                    scale: 1.333 * zoom,
                                };
                                let before = tbl.clone();
                                if on_paper(ui, paper, |ui| render_inline_table(ui, tbl, bslice.row_range, read_only, &letters, &mut whole)) {
                                    dirty = true;
                                    table_before = Some((bi, before));
                                }
                                match whole {
                                    Whole::Keep => {}
                                    Whole::Delete => delete_idx = Some(bi),
                                    Whole::Text => table_to_text = Some(bi),
                                }
                                ui.add_space(8.0);
                            }
                            DocBlock::Image { id, asset_key, width_pct, wrap, side_note, caption, .. } => {
                                let obj_id = *id;
                                let mut picture_edit = None;
 on_paper(ui, paper, |ui| super::inline_objects::page_object(ui, ("picture", obj_id), read_only, Margin::same(4), |ui, active| {
                                        let tex_id = egui::Id::unique(("wc_blk_img", obj_id, asset_key.as_str()));
                                        // `Some(None)` remembers an undecodable image so it is not re-decoded every frame.
                                        let tex = ui.ctx().data(|d| d.get_temp::<Option<egui::TextureHandle>>(tex_id)).unwrap_or_else(|| {
                                            let bytes = assets.files.materialize_lazy(asset_key)?;
                                            let th = image::load_from_memory(&bytes).ok().map(|img| img.into_rgba8()).and_then(|img| {
                                                let ci = crate::engine::pdf_view::safe_color_image_rgba([img.width() as usize, img.height() as usize], img.as_raw())?;
                                                crate::engine::pdf_view::safe_load_texture(ui.ctx(), format!("wc_bimg_{obj_id}"), ci, egui::TextureOptions::LINEAR)
                                            });
                                            ui.ctx().data_mut(|d| d.insert_temp(tex_id, th.clone()));
                                            th
                                        });
                                        let paint_pic = |ui: &mut Ui, max_w: f32| {
                                            if let Some(th) = &tex {
                                                let sz = th.resolution_vec2();
                                                let w = max_w.max(84.0);
                                                let h = w * (sz.y / sz.x.max(1.0));
                                                let shown = ui.image(egui::load::SizedTexture::new(th.id(), vec2(w, h)));
 if active { super::picture::crop_frame(ui, obj_id, shown.rect); }
                                            }
                                        };
                                        match *wrap {
                                            ImageWrap::Inline => { ui.vertical_centered(|ui| { paint_pic(ui, ui.available_width() * width_pct.clamp(0.2, 1.0)); }); }
                                            ImageWrap::FloatLeft => {
                                                ui.columns(2, |cs| {
                                                    let w = cs[0].available_width() * width_pct.clamp(0.4, 1.0);
                                                    paint_pic(&mut cs[0], w);
                                                    if cs[1].add(egui::TextEdit::multiline(side_note).frame(egui::Frame::NONE).interactive(!read_only).hint_text(crate::i18n::say("Wrapped text beside figure…")).desired_rows(4)).changed() { dirty = true; }
                                                });
                                            }
                                            ImageWrap::FloatRight => {
                                                ui.columns(2, |cs| {
                                                    if cs[0].add(egui::TextEdit::multiline(side_note).frame(egui::Frame::NONE).interactive(!read_only).hint_text(crate::i18n::say("Wrapped text beside figure…")).desired_rows(4)).changed() { dirty = true; }
                                                    let w = cs[1].available_width() * width_pct.clamp(0.4, 1.0);
                                                    paint_pic(&mut cs[1], w);
                                                });
                                            }
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            if read_only {
                                                ui.label(RichText::new(caption.as_str()).size(11.5).italics().color(text_secondary()));
                                            } else {
                                                if ui.add(crate::ui::theme::line_edit(caption).frame(egui::Frame::NONE).hint_text(crate::i18n::say("Figure caption…")).desired_width(180.0)).changed() { dirty = true; }
                                                if active {
 if tex.is_some() {
 let mut alt = alts.get(asset_key).cloned().unwrap_or_default();
 let typed;
 (picture_edit, typed) = super::picture::tools(ui, obj_id, &mut alt);
 if typed { dirty = true; alts.insert(asset_key.clone(), alt); }
 }
 for w_opt in ImageWrap::ALL {
                                                    if tool_chip(ui, crate::i18n::say(w_opt.label()), *wrap == w_opt).clicked() { *wrap = w_opt; dirty = true; }
                                                }
                                                if ui.add(crate::ui::widgets::LiquidSlider::new(width_pct, 0.25..=1.0).show_value(false).width(72.0)).changed() { dirty = true; }
                                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                    if dark_icon_button(ui, IconKind::Trash, false, crate::i18n::say("Remove image"), 22.0).clicked() { delete_idx = Some(bi); }
                                                });
 }
                                            }
                                        });
                                    }));
 if let Some(edit) = picture_edit {
 let before = asset_key.clone();
 match super::picture::change(assets, asset_key, edit) {
 Ok(()) => { dirty = true; if let Some(alt) = alts.get(&before).cloned() { alts.insert(asset_key.clone(), alt); } picture_before = Some((bi, before)); }
 Err(e) => eprintln!("The picture could not be changed: {e}"),
 }
 }
                                ui.add_space(8.0);
                            }
                            DocBlock::Equation { id, latex, caption, numbered } => {
                                if *numbered { eq_counter += 1; }
                                let eq_n = eq_counter;
                                let obj_id = *id;
                                on_paper(ui, paper, |ui| super::inline_objects::page_object(ui, ("equation", obj_id), read_only, Margin::same(4), |ui, active| {
                                        let fg = text_primary();
                                        let cache_key = egui::Id::unique(("wc_blk_eq", obj_id));
                                        let sig = (latex.clone(), text_primary());
                                        // Failures are cached per source too, so an invalid equation is not re-rasterized every frame.
                                        let tex = ui.ctx().data(|d| d.get_temp::<((String, Color32), Option<egui::TextureHandle>)>(cache_key))
                                            .filter(|(k, _)| *k == sig)
                                            .map(|(_, t)| t)
                                            .unwrap_or_else(|| {
                                                let col = crate::model::ink::RgbaColor::rgb(fg.r(), fg.g(), fg.b());
                                                let th = crate::engine::latex_svg::rasterize_latex_to_png(latex, col, 1.4).ok()
                                                    .and_then(|(png, _, _)| image::load_from_memory(&png).ok())
                                                    .and_then(|img| {
                                                        let img = img.into_rgba8();
                                                        let ci = crate::engine::pdf_view::safe_color_image_rgba([img.width() as usize, img.height() as usize], img.as_raw())?;
                                                        crate::engine::pdf_view::safe_load_texture(ui.ctx(), format!("wc_beq_{obj_id}"), ci, egui::TextureOptions::LINEAR)
                                                    });
                                                ui.ctx().data_mut(|d| d.insert_temp(cache_key, (sig, th.clone())));
                                                th
                                            });
                                        ui.horizontal(|ui| {
                                            if let Some(th) = tex {
                                                let sz = th.resolution_vec2();
                                                let sc = (ui.available_width() * 0.78 / sz.x.max(1.0)).min(0.65);
                                                ui.image(egui::load::SizedTexture::new(th.id(), sz * sc));
                                            } else {
                                                ui.label(RichText::new(latex.as_str()).size(14.0).family(mono_family()).color(text_primary()));
                                            }
                                            if *numbered {
                                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                    ui.label(RichText::new(format!("({eq_n})")).size(12.0).family(mono_family()).color(text_muted()));
                                                });
                                            }
                                        });
                                        if active {
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                if ui.add(crate::ui::theme::line_edit(latex).desired_width(220.0).font(FontId::monospace(11.5))).changed() { dirty = true; }
                                                if ui.add(crate::ui::theme::line_edit(caption).frame(egui::Frame::NONE).desired_width(120.0).hint_text(crate::i18n::say("Caption…"))).changed() { dirty = true; }
                                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                    if dark_icon_button(ui, IconKind::Trash, false, crate::i18n::say("Delete equation"), 22.0).clicked() { delete_idx = Some(bi); }
                                                });
                                            });
                                        }
                                    }));
                                ui.add_space(8.0);
                            }
                            DocBlock::Chart(ch) => {
                                let mut del_ch = false;
                                if on_paper(ui, paper, |ui| render_inline_chart(ui, ch, read_only, &mut del_ch)) { dirty = true; }
                                if del_ch { delete_idx = Some(bi); }
                                ui.add_space(8.0);
                            }
                            DocBlock::SmartArt(sa) => {
                                let mut del_sa = false;
                                if on_paper(ui, paper, |ui| render_inline_smartart(ui, sa, read_only, &mut del_sa)) { dirty = true; }
                                if del_sa { delete_idx = Some(bi); }
                                ui.add_space(8.0);
                            }
                            DocBlock::WordArt(wa) => {
                                let mut del_wa = false;
                                if on_paper(ui, paper, |ui| render_inline_wordart(ui, wa, read_only, &mut del_wa)) { dirty = true; }
                                if del_wa { delete_idx = Some(bi); }
                                ui.add_space(8.0);
                            }
                            DocBlock::FormControl(fc) => {
                                let mut del_fc = false;
                                if on_paper(ui, paper, |ui| render_inline_form_control(ui, fc, read_only, &mut del_fc)) { dirty = true; }
                                if del_fc { delete_idx = Some(bi); }
                                ui.add_space(6.0);
                            }
                            DocBlock::PageBreak { .. } => {
                                if !read_only {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(crate::i18n::say("─── Page Break ───")).size(10.0).family(mono_family()).color(text_muted()));
                                        if tool_chip(ui, "Remove Break", false).clicked() { delete_idx = Some(bi); }
                                    });
                                }
                            }
                            DocBlock::SectionBreak { next_page, landscape, columns, .. } => {
                                if !read_only {
                                    let desc = format!(
                                        "═══ {} ({}{}{}) ═══",
                                        crate::i18n::say("Section"),
                                        crate::i18n::say(if *next_page { "Next Page" } else { "Continuous" }),
                                        match landscape { Some(true) => crate::i18n::say(" · Landscape"), Some(false) => crate::i18n::say(" · Portrait"), None => "" },
                                        match columns { Some(c) => crate::i18n::fill(" · {c} Col", &[&c]), None => String::new() }
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(desc).size(10.0).family(mono_family()).color(ac_col));
                                        if tool_chip(ui, "Remove", false).clicked() { delete_idx = Some(bi); }
                                    });
                                }
                            }
                        }

                        word_data.alts = std::mem::take(&mut alts);
                        if let Some((at, before)) = picture_before.take() {
                            let mut snap = word_data.blocks.clone();
                            if let DocBlock::Image { asset_key, .. } = &mut snap[at] {
                                *asset_key = before;
                            }
                            wc.push_block_undo(&snap);
                        }
                        if let Some((at, before)) = table_before.take() {
                            // Typing in one cell is one step back, not one for every letter.
                            let step = ui.scope_id().with("table_step");
                            let same = before.rows.len() == match &word_data.blocks[at] {
                                DocBlock::Table(t) => t.rows.len(),
                                _ => 0,
                            };
                            let time = ui.input(|i| i.time);
                            let last: f64 = ui.data(|d| d.get_temp(step)).unwrap_or(-9.0);
                            ui.data_mut(|d| d.insert_temp(step, time));
                            if !same || time - last > 1.0 {
                                let mut snap = word_data.blocks.clone();
                                snap[at] = DocBlock::Table(before);
                                wc.push_block_undo(&snap);
                            }
                        }

                        if let Some((sbi, old_t, old_r)) = pending_undo_snap.take() {
                            let mut snap = word_data.blocks.clone();
                            if let Some(DocBlock::Paragraph { text: st, runs: sr, .. }) = snap.get_mut(sbi) {
                                *st = old_t;
                                *sr = old_r;
                            }
                            wc.push_block_undo(&snap);
                        }
                    }
                };

                let page_cols = if web_or_draft { 1 } else { (slice.columns as usize).clamp(1, 3) };
                if page_cols <= 1 || slice.column_slices.len() <= 1 {
                    if let Some(col0) = slice.column_slices.first() {
                        render_block_list(ui, col0, word_data, assets, wc);
                    }
                } else {
                    ui.columns(page_cols, |col_uis| {
                        for (ci, col_ui) in col_uis.iter_mut().enumerate() {
                            if let Some(bucket) = slice.column_slices.get(ci) && !bucket.is_empty() {
                                render_block_list(col_ui, bucket, word_data, assets, wc);
                            }
                        }
                    });
                }

                if !slice.footnotes.is_empty() {
                    ui.add_space(12.0);
                    let (sep_r, _) = ui.allocate_exact_size(vec2((this_inner_w * 0.35).max(80.0), 2.0), Sense::hover());
                    ui.painter().hline(sep_r.x_range(), sep_r.center().y, Stroke::new(1.0_f32, ink.gamma_multiply(0.32)));
                    ui.add_space(4.0);
                    for (fid, fbody) in &slice.footnotes {
                        ui.label(RichText::new(format!("{fid}. {fbody}")).size(10.0 * zoom.max(0.8)).color(ink.gamma_multiply(0.72)));
                    }
                }

                if !ftr_tmpl.trim().is_empty() {
                    ui.add_space(12.0);
                    let expanded = setup.expand_with_setup(ftr_tmpl, page_idx + 1, total_pages, doc_title, &today);
                    let (left, center, right) = PageSetup::split_zones(&expanded);
                    let hf_col = ink.gamma_multiply(0.55);
                    let hf_sz = 10.0 * zoom.max(0.8);
                    if left.is_empty() && right.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(center).size(hf_sz).color(hf_col));
                        });
                    } else {
                        ui.columns(3, |cols| {
                            cols[0].with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.label(RichText::new(left).size(hf_sz).color(hf_col));
                            });
                            cols[1].vertical_centered(|ui| {
                                ui.label(RichText::new(center).size(hf_sz).color(hf_col));
                            });
                            cols[2].with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(right).size(hf_sz).color(hf_col));
                            });
                        });
                    }
                }
            });
        let origin = page_frame.response.rect.min;
        dirty |= floats(
            ui,
            word_data,
            wc,
            slice,
            (origin, scale),
            (read_only, ink),
            false,
        );
        paint_page_decorations(
            ui.painter(),
            page_frame.response.rect,
            setup,
            ink,
            wc.show_gridlines,
        );
    };

    if side_by_side && pages.len() > 1 {
        let mut pi = 0usize;
        while pi < pages.len() {
            if pi > 0 {
                ui.add_space(16.0);
            }
            ui.horizontal_top(|ui| {
                render_one_page(ui, pi, &pages[pi], word_data, assets, wc);
                if pi + 1 < pages.len() {
                    ui.add_space(12.0);
                    render_one_page(ui, pi + 1, &pages[pi + 1], word_data, assets, wc);
                }
            });
            pi += 2;
        }
    } else if pages.len() > 6 {
        let z_bits = (zoom * 100.0).round() as u32;
        let clip = ui.clip_rect().expand(520.0);
        let active_bi = wc.active_block_idx;
        for (page_idx, slice) in pages.iter().enumerate() {
            if page_idx > 0 {
                ui.add_space(16.0);
            }
            let key = (doc_id, pag_sig, page_idx, z_bits);
            let est_h = PAGE_HEIGHTS
                .with(|m| m.borrow().get(&key).copied())
                .unwrap_or(paper_h_px.max(280.0));
            let next_y = ui.cursor().top();
            let est_rect =
                Rect::from_min_size(pos2(ui.cursor().left(), next_y), vec2(eff_page_w, est_h));
            let has_active = slice.block_indices.contains(&active_bi);
            if !has_active && (est_rect.bottom() < clip.top() || est_rect.top() > clip.bottom()) {
                ui.allocate_space(vec2(eff_page_w, est_h));
            } else {
                let top_before = ui.cursor().top();
                render_one_page(ui, page_idx, slice, word_data, assets, wc);
                let measured = (ui.cursor().top() - top_before).max(120.0);
                PAGE_HEIGHTS.with(|m| {
                    let mut map = m.borrow_mut();
                    if map.len() > 512 {
                        map.clear();
                    }
                    map.insert(key, measured);
                });
            }
        }
    } else {
        for (page_idx, slice) in pages.iter().enumerate() {
            if page_idx > 0 {
                ui.add_space(16.0);
            }
            render_one_page(ui, page_idx, slice, word_data, assets, wc);
        }
    }

    super::reach::after(ui.ctx(), wc, &word_data.blocks, field);

    if let Some(cs) = copy_cross_req {
        super::clip::copy(ui.ctx(), cs.extract(&word_data.blocks), assets);
    }
    if let Some(cs) = delete_cross_req {
        wc.push_block_undo(&word_data.blocks);
        let (nb, nc) = cs.delete_and_merge(&mut word_data.blocks);
        wc.cross_sel = None;
        wc.focus_block_req = Some((nb, nc));
        dirty = true;
    } else if let Some(bi) = plain_req
        && let Some(DocBlock::Paragraph { text, runs, .. }) = word_data.blocks.get(bi)
        && let Some((_, n)) = crate::engine::richtext::line_prefix(text)
    {
        let mut looks = decode_runs(runs, char_len(text));
        wc.push_undo_step(&word_data.blocks);
        if let DocBlock::Paragraph { text, runs, .. } = &mut word_data.blocks[bi] {
            crate::engine::richtext::replace_range(
                text,
                &mut looks,
                0,
                n,
                "",
                CharStyle::default(),
            );
            *runs = encode_runs(&looks);
        }
        wc.focus_block_req = Some((bi, 0));
        dirty = true;
    } else if let Some((lo, hi)) = bold_range_req {
        wc.push_block_undo(&word_data.blocks);
        for blk in word_data
            .blocks
            .iter_mut()
            .skip(lo)
            .take(hi.saturating_sub(lo) + 1)
        {
            if let DocBlock::Paragraph { text, runs, .. } = blk {
                let mut pa = decode_runs(runs, char_len(text));
                for c in &mut pa {
                    c.flags ^= BOLD;
                }
                *runs = encode_runs(&pa);
            }
        }
        dirty = true;
    } else if let Some((lo, hi)) = delete_range_req {
        wc.push_block_undo(&word_data.blocks);
        let end = (hi + 1).min(word_data.blocks.len());
        if lo < end {
            word_data.blocks.drain(lo..end);
        }
        if word_data.blocks.is_empty() {
            let id = word_data.alloc_id();
            word_data.blocks.push(DocBlock::Paragraph {
                id,
                text: String::new(),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
        }
        wc.active_block_idx = lo.min(word_data.blocks.len().saturating_sub(1));
        wc.block_range_sel = None;
        dirty = true;
    } else if let Some((bi, cpos)) = split_req
        && let Some(DocBlock::Paragraph {
            text, runs, props, ..
        }) = word_data.blocks.get(bi).cloned()
    {
        wc.push_block_undo(&word_data.blocks);
        let p_len = char_len(&text);
        let split_c = cpos.min(p_len);
        let byte_pos = text
            .char_indices()
            .nth(split_c)
            .map(|(b, _)| b)
            .unwrap_or(text.len());
        let left_t = text[..byte_pos].to_owned();
        let right_raw = text[byte_pos..].to_owned();
        let full_a = decode_runs(&runs, p_len);
        let left_runs = encode_runs(&full_a[..split_c]);
        let mut right_a = full_a[split_c..].to_vec();

        // Check if splitting an empty list item -> end list cleanly instead of spawning empty bullet!
        let next_pre = next_list_marker(&left_t, props.indent_left_mm, wc.list_scheme);
        if let Some(_pre) = next_pre
            && left_t.trim().len() <= 5
            && right_raw.is_empty()
            && crate::engine::richtext::line_prefix(&left_t)
                .is_some_and(|(_, plen)| char_len(&left_t) == plen)
        {
            let deep = props.indent_left_mm >= 5.0;
            if deep {
                // One level out first, as in Word.
                let (scheme, counts) = (wc.list_scheme, &mut wc.list_counts);
                indent(&mut word_data.blocks, &[bi], false, scheme, counts);
            } else if let Some(DocBlock::Paragraph {
                text: cur_t,
                runs: cur_r,
                ..
            }) = word_data.blocks.get_mut(bi)
            {
                cur_t.clear();
                cur_r.clear();
            }
            let caret = match &word_data.blocks[bi] {
                DocBlock::Paragraph { text, .. } => char_len(text),
                _ => 0,
            };
            wc.focus_block_req = Some((bi, caret));
        } else {
            let (mut new_text, mut new_caret) = (right_raw, 0usize);
            if let Some(pre) = next_list_marker(&left_t, props.indent_left_mm, wc.list_scheme) {
                let plen = char_len(&pre);
                new_text = format!("{pre}{new_text}");
                let mut pre_a = vec![CharStyle::default(); plen];
                pre_a.extend(right_a);
                right_a = pre_a;
                new_caret = plen;
            }
            if let Some(DocBlock::Paragraph {
                text: cur_t,
                runs: cur_r,
                ..
            }) = word_data.blocks.get_mut(bi)
            {
                *cur_t = left_t;
                *cur_r = left_runs;
            }
            let new_id = word_data.alloc_id();
            let mut next_props = props;
            next_props.heading_level = 0; // Enter after Heading creates Normal body paragraph like MS Word!
            next_props.page_break_before = false;
            let new_idx = word_data.insert_block_after(
                bi,
                DocBlock::Paragraph {
                    id: new_id,
                    text: new_text,
                    runs: encode_runs(&right_a),
                    props: next_props,
                },
            );
            wc.focus_block_req = Some((new_idx, new_caret));
        }
        dirty = true;
    } else if let Some(bi) = merge_prev_req
        && bi > 0
        && let Some(DocBlock::Paragraph {
            text: cur_t,
            runs: cur_r,
            ..
        }) = word_data.blocks.get(bi).cloned()
    {
        if matches!(
            word_data.blocks.get(bi - 1),
            Some(DocBlock::Paragraph { .. })
        ) {
            wc.push_block_undo(&word_data.blocks);
            let mut join_caret = 0usize;
            if let Some(DocBlock::Paragraph {
                text: prev_t,
                runs: prev_r,
                ..
            }) = word_data.blocks.get_mut(bi - 1)
            {
                let prev_len = char_len(prev_t);
                join_caret = prev_len;
                let mut merged_a = decode_runs(prev_r, prev_len);
                merged_a.extend(decode_runs(&cur_r, char_len(&cur_t)));
                prev_t.push_str(&cur_t);
                *prev_r = encode_runs(&merged_a);
            }
            word_data.blocks.remove(bi);
            wc.focus_block_req = Some((bi - 1, join_caret));
            dirty = true;
        }
    } else if let Some((bi, delta)) = nav_focus_delta {
        let mut target = bi as isize + delta;
        while target >= 0 && (target as usize) < word_data.blocks.len() {
            if let Some(DocBlock::Paragraph { text, .. }) = word_data.blocks.get(target as usize) {
                let c = if delta < 0 { char_len(text) } else { 0 };
                wc.focus_block_req = Some((target as usize, c));
                break;
            }
            target += delta;
        }
    } else if let Some(before) = add_para_before {
        wc.push_block_undo(&word_data.blocks);
        let id = word_data.alloc_id();
        let pos = before.min(word_data.blocks.len());
        word_data.blocks.insert(
            pos,
            DocBlock::Paragraph {
                id,
                text: String::new(),
                runs: Vec::new(),
                props: ParaProps::default(),
            },
        );
        wc.focus_block_req = Some((pos, 0));
        dirty = true;
    } else if let Some(after) = add_para_after {
        wc.push_block_undo(&word_data.blocks);
        let id = word_data.alloc_id();
        let ni = word_data.insert_block_after(
            after,
            DocBlock::Paragraph {
                id,
                text: String::new(),
                runs: Vec::new(),
                props: ParaProps::default(),
            },
        );
        wc.focus_block_req = Some((ni, 0));
        dirty = true;
    } else if let Some(di) = dup_idx
        && let Some(mut cloned) = word_data.blocks.get(di).cloned()
    {
        wc.push_block_undo(&word_data.blocks);
        let new_id = word_data.alloc_id();
        match &mut cloned {
            DocBlock::Float(f) => (f.x_mm, f.y_mm) = (f.x_mm + 8.0, f.y_mm + 8.0),
            DocBlock::Paragraph { id, .. }
            | DocBlock::Image { id, .. }
            | DocBlock::Equation { id, .. }
            | DocBlock::PageBreak { id }
            | DocBlock::SectionBreak { id, .. } => *id = new_id,
            DocBlock::Table(t) => t.id = new_id,
            DocBlock::Chart(c) => c.id = new_id,
            DocBlock::SmartArt(s) => s.id = new_id,
            DocBlock::WordArt(w) => w.id = new_id,
            DocBlock::FormControl(f) => f.id = new_id,
        }
        let ni = word_data.insert_block_after(di, cloned);
        wc.focus_block_req = Some((ni, 0));
        dirty = true;
    } else if let Some((bi, lo, hi)) = cut_req
        && bi < word_data.blocks.len()
    {
        let before = word_data.blocks.clone();
        if let Some(DocBlock::Paragraph { text, runs, .. }) = word_data.blocks.get_mut(bi) {
            let plen = char_len(text);
            let lo = lo.min(plen);
            let hi = hi.min(plen);
            if lo < hi {
                let mut attrs_mut = decode_runs(runs, plen);
                crate::engine::richtext::replace_range(
                    text,
                    &mut attrs_mut,
                    lo,
                    hi,
                    "",
                    Default::default(),
                );
                *runs = encode_runs(&attrs_mut);
                wc.active_sel = (lo, lo);
                wc.focus_block_req = Some((bi, lo));
                wc.push_block_undo(&before);
                dirty = true;
            }
        }
    } else if let Some((mut bi, mut lo, mut hi, piece)) = paste_req
        && bi < word_data.blocks.len()
    {
        wc.push_undo_step(&word_data.blocks);
        if let Some(cs) = wc.cross_sel.take() {
            (bi, lo) = cs.delete_and_merge(&mut word_data.blocks);
            hi = lo;
        }
        wc.focus_block_req = Some(word_data.put_piece(bi, (lo, hi), piece));
        dirty = true;
    } else if let Some((bi, delta)) = size_delta_req
        && bi < word_data.blocks.len()
    {
        let before = word_data.blocks.clone();
        if let Some(DocBlock::Paragraph { text, runs, .. }) = word_data.blocks.get_mut(bi) {
            let plen = char_len(text);
            let (a, b) = wc.active_sel;
            let (lo, hi) = if a < b && b <= plen {
                (a, b)
            } else {
                (0, plen)
            };
            let mut pa = decode_runs(runs, plen);
            for ch in pa.iter_mut().skip(lo).take(hi.saturating_sub(lo)) {
                let now = ch.half_points(meta.default_size_pt) as i16;
                ch.set_half_points((now + i16::from(delta) * 2).clamp(16, 144) as u16);
            }
            *runs = encode_runs(&pa);
            wc.push_block_undo(&before);
            dirty = true;
        }
    } else if let Some((bi, flag)) = toggle_fmt_req
        && bi < word_data.blocks.len()
    {
        let before = word_data.blocks.clone();
        if let Some(DocBlock::Paragraph { text, runs, .. }) = word_data.blocks.get_mut(bi) {
            let plen = char_len(text);
            let (a, b) = wc.active_sel;
            let (lo, hi) = if a < b && b <= plen {
                (a, b)
            } else {
                (0, plen)
            };
            let mut pa = decode_runs(runs, plen);
            for ch in pa.iter_mut().skip(lo).take(hi.saturating_sub(lo)) {
                ch.flags ^= flag;
            }
            *runs = encode_runs(&pa);
            wc.push_block_undo(&before);
            dirty = true;
        }
    } else if let Some((idx, d)) = move_req {
        wc.push_block_undo(&word_data.blocks);
        if let Some(next) = word_data.move_block(idx, d) {
            wc.active_block_idx = next;
            dirty = true;
        }
    } else if let Some(idx) = table_to_text
        && let Some(DocBlock::Table(table)) = word_data.blocks.get(idx)
    {
        let lines: Vec<String> = table.to_text().lines().map(str::to_owned).collect();
        wc.push_block_undo(&word_data.blocks);
        word_data.blocks.remove(idx);
        for (n, text) in lines.into_iter().enumerate() {
            let id = word_data.alloc_id();
            let line = DocBlock::Paragraph {
                id,
                text,
                runs: Vec::new(),
                props: ParaProps::default(),
            };
            word_data.blocks.insert(idx + n, line);
        }
        dirty = true;
    } else if let Some(idx) = delete_idx
        && idx < word_data.blocks.len()
    {
        wc.push_block_undo(&word_data.blocks);
        word_data.blocks.remove(idx);
        if word_data.blocks.is_empty() {
            let id = word_data.alloc_id();
            word_data.blocks.push(DocBlock::Paragraph {
                id,
                text: String::new(),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
        }
        wc.active_block_idx = wc
            .active_block_idx
            .min(word_data.blocks.len().saturating_sub(1));
        dirty = true;
    }

    (dirty, total_pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers};

    /// One frame of the page. Gives the galleys of what was drawn.
    fn frame(
        ctx: &egui::Context,
        wc: &mut WordCraftState,
        data: &mut WordDocumentData,
        events: Vec<Event>,
    ) -> Vec<std::sync::Arc<egui::Galley>> {
        let raw = egui::RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 1200.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let (dirty, _) = show_block_flow_document(
                ui,
                uuid::Uuid::nil(),
                "",
                None,
                &crate::ui::text_editor::FontBook::default(),
                &FlowMeta::default(),
                &PageSetup::default(),
                data,
                &mut NotebookAssets::default(),
                wc,
                "",
                false,
                Color32::WHITE,
                Color32::BLACK,
                700.0,
                1000.0,
                (40, 40, 40, 40),
                1.0,
                false,
            );
            if dirty {
                wc.follow(data);
            }
        });
        out.textures_delta.clear();
        fn texts(shape: &egui::Shape, out: &mut Vec<std::sync::Arc<egui::Galley>>) {
            match shape {
                egui::Shape::Text(t) => out.push(std::sync::Arc::clone(&t.galley)),
                egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut found));
        found
    }

    fn key(key: Key) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    }

    fn document(lines: &[&str]) -> (egui::Context, WordCraftState, WordDocumentData) {
        let mut data = WordDocumentData::default();
        data.blocks = plain_piece(&lines.join("\n"), CharStyle::default());
        for i in 0..data.blocks.len() {
            let id = data.alloc_id();
            data.blocks[i].set_id(id);
        }
        let mut wc = WordCraftState::default();
        wc.follow(&mut data);
        (egui::Context::default(), wc, data)
    }

    fn told(data: &WordDocumentData) -> Vec<&str> {
        data.blocks
            .iter()
            .map(|b| match b {
                DocBlock::Paragraph { text, .. } => text.as_str(),
                _ => "#",
            })
            .collect()
    }

    #[test]
    fn a_link_shows_its_words_until_the_cursor_is_in_it() {
        let line = "a [link](https://example.org/long/address) b[^1]";
        let (ctx, mut wc, mut data) = document(&[line, "", "[^1]: note"]);
        let hidden = |shown: Vec<std::sync::Arc<egui::Galley>>| {
            let g = shown.into_iter().find(|g| g.text() == line).unwrap();
            let x = |c| g.pos_from_cursor(egui::text::CCursor::new(c)).left();
            (x(7) - x(3), x(42) - x(7), x(48) - x(44))
        };
        frame(&ctx, &mut wc, &mut data, Vec::new());
        let (words, address, note) = hidden(frame(&ctx, &mut wc, &mut data, Vec::new()));
        assert!(words > 10.0 && address < 2.0, "{words} {address}");
        assert!(note > 2.0 && note < 10.0, "{note}");
        wc.focus_block_req = Some((0, 5));
        frame(&ctx, &mut wc, &mut data, Vec::new());
        frame(&ctx, &mut wc, &mut data, Vec::new());
        let (_, address, _) = hidden(frame(&ctx, &mut wc, &mut data, Vec::new()));
        assert!(address > 50.0, "{address}");
    }

    #[test]
    fn enter_and_backspace_keep_a_list_in_order() {
        let (ctx, mut wc, mut data) = document(&["1. one", "2. two", "3. six"]);
        let press = |wc: &mut _, data: &mut _, events| {
            frame(&ctx, wc, data, events);
            frame(&ctx, wc, data, Vec::new());
        };
        wc.focus_block_req = Some((0, 6));
        press(&mut wc, &mut data, Vec::new());
        press(&mut wc, &mut data, key(Key::Enter));
        press(&mut wc, &mut data, vec![Event::Text("new".into())]);
        assert_eq!(told(&data), ["1. one", "2. new", "3. two", "4. six"]);
        // At the start of an item the marker goes first.
        wc.focus_block_req = Some((2, 3));
        press(&mut wc, &mut data, Vec::new());
        press(&mut wc, &mut data, key(Key::Backspace));
        assert_eq!(told(&data), ["1. one", "2. new", "two", "3. six"]);
        press(&mut wc, &mut data, key(Key::Backspace));
        assert_eq!(told(&data), ["1. one", "2. newtwo", "3. six"]);
    }
}
