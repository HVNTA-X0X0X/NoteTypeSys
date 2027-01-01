//! WordCraft ruler, page decorations, wavy underlines, header/footer bar, navigation pane, and outline view.

use crate::engine::autocorrect::FixCategory;
use crate::engine::autocorrect::TextFix;
use crate::engine::pagesetup::PageSetup;
use crate::engine::richtext::CharStyle;
use crate::engine::styles::outline;
use crate::engine::wordcraft::DocBlock;
use crate::engine::wordcraft::ParaProps;
use crate::engine::wordcraft::TabLeader;
use crate::engine::wordcraft::TabStop;
use crate::engine::wordcraft::WordCraftState;
use crate::engine::wordcraft::WordDocumentData;
use crate::engine::wordcraft::extract_bookmarks;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::spoken::Tip as _;
use crate::ui::theme::*;
use crate::ui::widgets::all_caps_label;
use crate::ui::widgets::tool_chip;
use egui::Align;
use egui::Align2;
use egui::Color32;
use egui::CornerRadius;
use egui::FontId;
use egui::Frame;
use egui::Margin;
use egui::Pos2;
use egui::Rect;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::pos2;
use egui::vec2;

pub fn paint_ruler(
    ui: &mut Ui,
    page_w: f32,
    setup: &mut PageSetup,
    active_para_props: Option<&mut ParaProps>,
    m_left_px: f32,
    m_right_px: f32,
    paper_w_mm: f32,
) -> bool {
    let mut dirty = false;
    let (rect, _) = ui.allocate_exact_size(vec2(page_w, 20.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), fill_soft());
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, border_subtle()),
        egui::StrokeKind::Inside,
    );

    let inner = Rect::from_min_max(
        pos2(
            (rect.left() + m_left_px).min(rect.center().x),
            rect.top() + 2.0,
        ),
        pos2(
            (rect.right() - m_right_px).max(rect.center().x),
            rect.bottom() - 2.0,
        ),
    );
    p.rect_filled(inner, CornerRadius::same(2), card_fill());

    let total_cm = (paper_w_mm / 10.0).max(5.0);
    let px_per_cm = page_w / total_cm;
    let max_cm = total_cm.floor() as i32;
    let tick_col = text_muted();
    for cm in 1..max_cm {
        let x = rect.left() + cm as f32 * px_per_cm;
        if x < rect.left() + 6.0 || x > rect.right() - 6.0 {
            continue;
        }
        p.line_segment(
            [pos2(x, rect.bottom() - 5.0), pos2(x, rect.bottom() - 1.0)],
            Stroke::new(1.0_f32, tick_col),
        );
        if px_per_cm >= 22.0 || cm % 2 == 0 {
            let mut cbuf = crate::ui::kit_widgets::StackStr::<8>::new();
            let _ = core::fmt::Write::write_fmt(&mut cbuf, format_args!("{cm}"));
            p.text(
                pos2(x, rect.top() + 7.0),
                Align2::CENTER_CENTER,
                cbuf.as_str(),
                FontId::monospace(8.5),
                tick_col,
            );
        }
        let half_x = x - px_per_cm * 0.5;
        if half_x > rect.left() + 4.0 {
            p.line_segment(
                [
                    pos2(half_x, rect.bottom() - 3.0),
                    pos2(half_x, rect.bottom() - 1.0),
                ],
                Stroke::new(1.0_f32, tick_col.gamma_multiply(0.55)),
            );
        }
    }

    let ac = document_accent();
    let mm_per_px = paper_w_mm / page_w.max(1.0);
    let lh_r = Rect::from_center_size(pos2(inner.left(), rect.center().y), vec2(12.0, 18.0));
    let lh = ui.interact(lh_r, ui.scope_id().with("wc_ruler_left"), Sense::drag());
    if lh.dragged() {
        setup.margins_mm[3] =
            (setup.margins_mm[3] + lh.drag_delta().x * mm_per_px).clamp(8.0, 65.0);
        dirty = true;
    }
    let rh_r = Rect::from_center_size(pos2(inner.right(), rect.center().y), vec2(12.0, 18.0));
    let rh = ui.interact(rh_r, ui.scope_id().with("wc_ruler_right"), Sense::drag());
    if rh.dragged() {
        setup.margins_mm[1] =
            (setup.margins_mm[1] - rh.drag_delta().x * mm_per_px).clamp(8.0, 65.0);
        dirty = true;
    }
    let lh = lh
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .tip("Drag left margin");
    let rh = rh
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .tip("Drag right margin");
    p.circle_filled(
        pos2(inner.left(), rect.center().y),
        if lh.hovered() || lh.dragged() {
            4.2
        } else {
            3.2
        },
        ac,
    );
    p.circle_filled(
        pos2(inner.right(), rect.center().y),
        if rh.hovered() || rh.dragged() {
            4.2
        } else {
            3.2
        },
        ac,
    );

    if let Some(pp) = active_para_props {
        let ind_x = (inner.left() + pp.indent_left_mm / mm_per_px)
            .clamp(inner.left(), inner.right() - 12.0);
        let first_x = (inner.left() + (pp.indent_left_mm + pp.first_line_mm) / mm_per_px)
            .clamp(inner.left(), inner.right() - 12.0);
        let fl_r = Rect::from_center_size(pos2(first_x, rect.top() + 4.5), vec2(10.0, 9.0));
        let flh = ui.interact(
            fl_r,
            ui.scope_id().with("wc_ruler_first_line"),
            Sense::drag(),
        );
        if flh.dragged() {
            pp.first_line_mm =
                (pp.first_line_mm + flh.drag_delta().x * mm_per_px).clamp(-30.0, 30.0);
            dirty = true;
        }
        let _ = flh
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .tip("Drag first-line indent");
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(first_x - 3.5, rect.top() + 1.5),
                pos2(first_x + 3.5, rect.top() + 1.5),
                pos2(first_x, rect.top() + 7.0),
            ],
            text_primary(),
            Stroke::NONE,
        ));
        let ih_r = Rect::from_center_size(pos2(ind_x, rect.bottom() - 5.5), vec2(10.0, 10.0));
        let ih = ui.interact(ih_r, ui.scope_id().with("wc_ruler_indent"), Sense::drag());
        if ih.dragged() {
            pp.indent_left_mm =
                (pp.indent_left_mm + ih.drag_delta().x * mm_per_px).clamp(0.0, 50.0);
            dirty = true;
        }
        let _ = ih
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .tip("Drag paragraph left indent");
        p.rect_filled(
            Rect::from_center_size(pos2(ind_x, rect.bottom() - 5.0), vec2(6.0, 4.5)),
            CornerRadius::same(1),
            text_primary(),
        );

        // Paint existing custom tab stops on the ruler track + double-click track to add a tab stop
        for ts in &pp.tab_stops {
            let tx = (rect.left() + ts.pos_mm / mm_per_px)
                .clamp(inner.left() + 4.0, inner.right() - 4.0);
            p.line_segment(
                [pos2(tx, rect.bottom() - 7.0), pos2(tx, rect.bottom() - 2.0)],
                Stroke::new(1.6_f32, ac),
            );
            p.line_segment(
                [
                    pos2(tx, rect.bottom() - 2.0),
                    pos2(tx + 4.0, rect.bottom() - 2.0),
                ],
                Stroke::new(1.6_f32, ac),
            );
        }
        let track_resp = ui.interact(inner, ui.scope_id().with("wc_ruler_tabs"), Sense::click());
        if track_resp.double_clicked()
            && let Some(pos) = track_resp.interact_pointer_pos()
        {
            let mm = ((pos.x - rect.left()) * mm_per_px).clamp(15.0, (paper_w_mm - 15.0).max(15.0));
            pp.tab_stops = vec![TabStop {
                pos_mm: mm,
                align: 2,
                leader: TabLeader::Dots,
            }];
            dirty = true;
        }
    }
    dirty
}

/// Paints subtle alignment gridlines, page borders, and diagonal watermark onto a physical page rect.
pub fn paint_page_decorations(
    painter: &egui::Painter,
    page_rect: Rect,
    setup: &PageSetup,
    ink: Color32,
    show_gridlines: bool,
) {
    if show_gridlines {
        let step = 24.0_f32;
        let gc = ink.gamma_multiply(0.06);
        let mut x = page_rect.left() + step;
        while x < page_rect.right() {
            painter.line_segment(
                [pos2(x, page_rect.top()), pos2(x, page_rect.bottom())],
                Stroke::new(1.0_f32, gc),
            );
            x += step;
        }
        let mut y = page_rect.top() + step;
        while y < page_rect.bottom() {
            painter.line_segment(
                [pos2(page_rect.left(), y), pos2(page_rect.right(), y)],
                Stroke::new(1.0_f32, gc),
            );
            y += step;
        }
    }

    match setup.page_border {
        1 => {
            painter.rect_stroke(
                page_rect.shrink(12.0),
                CornerRadius::same(4),
                Stroke::new(1.0_f32, ink.gamma_multiply(0.28)),
                egui::StrokeKind::Inside,
            );
        }
        2 => {
            painter.rect_stroke(
                page_rect.shrink(12.0),
                CornerRadius::same(4),
                Stroke::new(2.0_f32, ink.gamma_multiply(0.42)),
                egui::StrokeKind::Inside,
            );
        }
        3 => {
            painter.rect_stroke(
                page_rect.shrink(10.0),
                CornerRadius::same(4),
                Stroke::new(1.0_f32, ink.gamma_multiply(0.42)),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                page_rect.shrink(15.0),
                CornerRadius::same(4),
                Stroke::new(1.0_f32, ink.gamma_multiply(0.28)),
                egui::StrokeKind::Inside,
            );
        }
        _ => {}
    }

    let wm = setup.watermark.trim();
    if !wm.is_empty() {
        let wm_size = (page_rect.width() * 0.11).clamp(28.0, 64.0);
        painter.text(
            page_rect.center(),
            Align2::CENTER_CENTER,
            wm,
            FontId::new(wm_size, semibold_family()),
            ink.gamma_multiply(0.09),
        );
    }
}

/// Paints crisp wavy proofreading underlines beneath autocorrect fixes in a paragraph galley.
pub fn paint_wavy_underlines(
    painter: &egui::Painter,
    galley: &egui::Galley,
    galley_pos: Pos2,
    text: &str,
    fixes: &[TextFix],
) {
    if fixes.is_empty() {
        return;
    }
    let off = galley_pos.to_vec2();
    for fix in fixes.iter().take(256) {
        if fix.range.end > text.len()
            || !text.is_char_boundary(fix.range.start)
            || !text.is_char_boundary(fix.range.end)
        {
            continue;
        }
        let ca = text[..fix.range.start].chars().count();
        let cb = ca + text[fix.range.clone()].chars().count();
        let ra = galley
            .pos_from_cursor(egui::text::CCursor::new(ca))
            .translate(off);
        let rb = galley
            .pos_from_cursor(egui::text::CCursor::new(cb))
            .translate(off);
        if (ra.bottom() - rb.bottom()).abs() > 8.0 || rb.right() <= ra.left() + 2.0 {
            continue;
        }
        let col = match fix.category {
            FixCategory::Spelling => ACCENT_DANGER,
            FixCategory::Grammar => accent_color(),
            _ => status_warning(),
        };
        let y = ra.bottom() - 1.0;
        let mut x = ra.left();
        let mut up = true;
        let step = 3.0_f32;
        let mut pts = Vec::with_capacity((((rb.right() - ra.left()) / step) as usize).clamp(2, 64));
        while x <= rb.right() {
            pts.push(pos2(x, if up { y - 1.2 } else { y + 1.2 }));
            x += step;
            up = !up;
        }
        if pts.len() >= 2 {
            painter.add(egui::Shape::line(pts, Stroke::new(1.2_f32, col)));
        }
    }
}

/// Lines egui does not draw itself: double, dotted, dashed, wavy and thick ones below letters, and
/// two through them.
pub(super) fn paint_letter_effects(
    painter: &egui::Painter,
    galley: &egui::Galley,
    at: Pos2,
    runs: &crate::engine::richtext::AttrRuns,
    ink: Color32,
    tint: impl Fn(u32) -> Color32,
) {
    use crate::engine::richtext::{CharStyle, DOUBLE_STRIKE, HIDDEN, STRIKE};
    let drawn = |st: &CharStyle| {
        let twice = st.has(STRIKE) && st.fx & DOUBLE_STRIKE != 0;
        twice || st.line_below().is_some_and(|k| k > 0) || st.fx & HIDDEN != 0
    };
    let mut from = 0usize;
    let ranges: Vec<(usize, usize, CharStyle)> = runs
        .iter()
        .map(|&(n, st)| {
            from += n as usize;
            (from - n as usize, from, st)
        })
        .filter(|r| drawn(&r.2))
        .collect();
    let mut first = 0usize;
    for row in &galley.rows {
        let letters = row.glyphs.len();
        let off = at + row.pos.to_vec2();
        for &(a, b, st) in &ranges {
            let (a, b) = (a.max(first), b.min(first + letters));
            if a >= b {
                continue;
            }
            let (g0, g1) = (&row.glyphs[a - first], &row.glyphs[b - first - 1]);
            let (left, right) = (off.x + g0.pos.x, off.x + g1.max_x());
            let size = g0.font_height * 0.8;
            let base = off.y + g0.pos.y;
            let color = if st.color == 0 { ink } else { tint(st.color) };
            let pen = Stroke::new((size / 14.0).max(1.0), color);
            let y = base + size * 0.16;
            let kind = if st.fx & HIDDEN != 0 {
                Some(2)
            } else {
                st.line_below()
            };
            line_below(painter, left, right, y, pen, kind.unwrap_or(0));
            if st.has(STRIKE) && st.fx & DOUBLE_STRIKE != 0 {
                let gap = pen.width * 1.4;
                let mid = base - size * 0.3;
                painter.hline(left..=right, mid - gap, pen);
                painter.hline(left..=right, mid + gap, pen);
            }
        }
        first += letters + usize::from(row.ends_with_newline);
    }
}

fn line_below(painter: &egui::Painter, left: f32, right: f32, y: f32, pen: Stroke, kind: usize) {
    let ends = [pos2(left, y), pos2(right, y)];
    match kind {
        1 => {
            painter.hline(left..=right, y - pen.width * 0.5, pen);
            painter.hline(left..=right, y + pen.width * 2.0, pen);
        }
        2 => {
            let gap = pen.width * 3.0;
            painter.extend(egui::Shape::dotted_line(
                &ends,
                pen.color,
                gap,
                pen.width * 0.7,
            ));
        }
        3 => {
            let long = pen.width * 4.0;
            painter.extend(egui::Shape::dashed_line(&ends, pen, long, long * 0.6));
        }
        4 => {
            let step = pen.width * 2.2;
            let n = ((right - left) / step).ceil().max(1.0) as usize;
            let wave = (0..=n).map(|i| {
                let up = if i % 2 == 0 { -0.8 } else { 0.8 };
                pos2((left + step * i as f32).min(right), y + pen.width * up)
            });
            painter.add(egui::Shape::line(wave.collect(), pen));
        }
        5 => {
            let pen = Stroke::new(pen.width * 2.2, pen.color);
            painter.hline(left..=right, y, pen);
        }
        _ => {}
    }
}

/// Inline Header & Footer quick editor bar (Insert > Header & Footer).
pub fn show_hf_inline_bar(ui: &mut Ui, setup: &mut PageSetup, open: &mut bool) -> bool {
    let mut dirty = false;
    ui.add_space(4.0);
    Frame::new()
        .fill(fill_soft())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(crate::i18n::say("Header"))
                        .size(11.5)
                        .strong()
                        .color(text_secondary()),
                );
                if ui
                    .add(
                        crate::ui::theme::line_edit(&mut setup.header)
                            .hint_text(crate::i18n::say("{title} · {date}"))
                            .desired_width(180.0),
                    )
                    .changed()
                {
                    dirty = true;
                }
                ui.label(
                    RichText::new(crate::i18n::say("Footer"))
                        .size(11.5)
                        .strong()
                        .color(text_secondary()),
                );
                if ui
                    .add(
                        crate::ui::theme::line_edit(&mut setup.footer)
                            .hint_text(crate::i18n::say("Page {page} of {pages}"))
                            .desired_width(180.0),
                    )
                    .changed()
                {
                    dirty = true;
                }
                if tool_chip(ui, "+ Page #", false).clicked() && !setup.footer.contains("{page}") {
                    if !setup.footer.is_empty() {
                        setup.footer.push_str("  ·  ");
                    }
                    setup.footer.push_str("Page {page} of {pages}");
                    dirty = true;
                }
                if tool_chip(ui, "Diff. 1st Page", setup.different_first_page).clicked() {
                    setup.different_first_page = !setup.different_first_page;
                    dirty = true;
                }
                if tool_chip(ui, "Odd/Even", setup.different_odd_even).clicked() {
                    setup.different_odd_even = !setup.different_odd_even;
                    dirty = true;
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if dark_icon_button(
                        ui,
                        IconKind::Close,
                        false,
                        crate::i18n::say("Close Header & Footer bar"),
                        24.0,
                    )
                    .clicked()
                    {
                        *open = false;
                    }
                });
            });
            if setup.different_first_page {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::say("1st Header"))
                            .size(11.0)
                            .strong()
                            .color(accent_ink()),
                    );
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut setup.first_header)
                                .hint_text(crate::i18n::say("Leave blank to hide on Page 1"))
                                .desired_width(172.0),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.label(
                        RichText::new(crate::i18n::say("1st Footer"))
                            .size(11.0)
                            .strong()
                            .color(accent_ink()),
                    );
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut setup.first_footer)
                                .hint_text(crate::i18n::say("First-page footer…"))
                                .desired_width(172.0),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                });
            }
            if setup.different_odd_even {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::say("Even Header"))
                            .size(11.0)
                            .strong()
                            .color(accent_ink()),
                    );
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut setup.even_header)
                                .hint_text(crate::i18n::say("Even-page header…"))
                                .desired_width(172.0),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.label(
                        RichText::new(crate::i18n::say("Even Footer"))
                            .size(11.0)
                            .strong()
                            .color(accent_ink()),
                    );
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut setup.even_footer)
                                .hint_text(crate::i18n::say("Even-page footer…"))
                                .desired_width(172.0),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                });
            }
        });
    dirty
}

/// Left Navigation Pane (View > Navigation Pane): clickable Headings outline + Bookmarks.
pub fn show_nav_pane(
    ui: &mut Ui,
    text: &str,
    attrs: &[CharStyle],
    word_data: &WordDocumentData,
    avail_h: f32,
    active_block_out: &mut Option<usize>,
    jump_out: &mut Option<(usize, usize)>,
    close_out: &mut bool,
) {
    Frame::new()
        .fill(bg_panel())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .show(ui, |ui| {
            ui.set_width(216.0);
            ui.set_min_height((avail_h - 24.0).max(180.0));
            ui.horizontal(|ui| {
                all_caps_label(ui, "NAVIGATION", 10.5, text_muted());
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if dark_icon_button(
                        ui,
                        IconKind::Close,
                        false,
                        crate::i18n::say("Close Navigation Pane"),
                        24.0,
                    )
                    .clicked()
                    {
                        *close_out = true;
                    }
                });
            });
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt("wc_nav_pane_scroll")
                .max_height((avail_h - 72.0).max(140.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(crate::i18n::say("Headings"))
                            .size(12.0)
                            .strong()
                            .color(text_primary()),
                    );
                    ui.add_space(4.0);
                    let mut any_h = false;
                    for (bi, blk) in word_data.blocks.iter().enumerate() {
                        let hl = blk.heading_level();
                        if hl > 0
                            && let DocBlock::Paragraph { text: pt, .. } = blk
                        {
                            let title = pt.trim_start_matches('#').trim();
                            if !title.is_empty() {
                                any_h = true;
                                let indent = (hl.saturating_sub(1).min(3) as f32) * 12.0;
                                ui.horizontal(|ui| {
                                    ui.add_space(indent);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(title)
                                                    .size(12.0)
                                                    .color(text_secondary()),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        *active_block_out = Some(bi);
                                    }
                                });
                            }
                        }
                    }
                    if !any_h {
                        for h in outline(text, attrs) {
                            any_h = true;
                            let indent = (h.level.saturating_sub(1) as f32) * 12.0;
                            ui.horizontal(|ui| {
                                ui.add_space(indent);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(&h.title)
                                                .size(12.0)
                                                .color(text_secondary()),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    *jump_out = Some((h.start, h.start));
                                }
                            });
                        }
                    }
                    if !any_h {
                        ui.label(
                            RichText::new(crate::i18n::say(
                                "Apply Heading 1–3 styles to navigate sections here.",
                            ))
                            .size(11.5)
                            .color(text_muted()),
                        );
                    }
                    let bms = extract_bookmarks(text);
                    if !bms.is_empty() {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(crate::i18n::say("Bookmarks"))
                                .size(12.0)
                                .strong()
                                .color(text_primary()),
                        );
                        for (name, pos) in bms {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("#{name}"))
                                            .size(11.5)
                                            .color(accent_ink()),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                *jump_out = Some((pos, pos));
                            }
                        }
                    }
                });
        });
}

/// Word-style Collapsible Hierarchical Outline View (`View > Outline`).
pub fn show_outline_view(
    ui: &mut Ui,
    word_data: &mut WordDocumentData,
    wc: &mut WordCraftState,
) -> bool {
    let mut dirty = false;
    let mut move_req: Option<(usize, isize)> = None;
    let mut cur_collapsed_level: Option<u8> = None;

    Frame::new()
        .fill(card_fill())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                all_caps_label(ui, "DOCUMENT OUTLINE VIEW", 11.0, text_muted());
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if tool_chip(ui, "Expand All", false).clicked() {
                        wc.collapsed_outline_ids.clear();
                    }
                });
            });
            ui.add_space(8.0);
            for bi in 0..word_data.blocks.len() {
                let hl = word_data.blocks[bi].heading_level();
                let bid = word_data.blocks[bi].id();
                if let Some(cl) = cur_collapsed_level {
                    if hl > 0 && hl <= cl {
                        cur_collapsed_level = None;
                    } else {
                        continue;
                    }
                }
                let is_collapsed = wc.collapsed_outline_ids.contains(&bid);
                if hl > 0 && is_collapsed {
                    cur_collapsed_level = Some(hl);
                }

                let indent = match hl {
                    1 => 0.0,
                    2 => 20.0,
                    3 => 40.0,
                    4 => 0.0,
                    _ => 56.0,
                };
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    if hl > 0 {
                        if tool_chip(ui, if is_collapsed { "▸" } else { "▾" }, is_collapsed)
                            .clicked()
                        {
                            if is_collapsed {
                                wc.collapsed_outline_ids.retain(|&id| id != bid);
                            } else {
                                wc.collapsed_outline_ids.push(bid);
                            }
                        }
                    } else {
                        ui.label(RichText::new("•").size(12.0).color(text_muted()));
                    }
                    match &mut word_data.blocks[bi] {
                        DocBlock::Float(f) => {
                            ui.label(crate::i18n::say(f.shape.label()));
                        }
                        DocBlock::Paragraph { text, props, .. } => {
                            let sz = match hl {
                                1 => 16.0,
                                2 => 14.0,
                                3 => 13.0,
                                4 => 18.0,
                                _ => 12.5,
                            };
                            if ui
                                .add(
                                    crate::ui::theme::line_edit(text)
                                        .frame(egui::Frame::NONE)
                                        .desired_width(360.0)
                                        .font(FontId::new(
                                            sz,
                                            if hl > 0 {
                                                semibold_family()
                                            } else {
                                                egui::FontFamily::Proportional
                                            },
                                        )),
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                            if tool_chip(ui, "←", false).tip("Promote").clicked() {
                                props.heading_level = if props.heading_level <= 1 {
                                    1
                                } else {
                                    props.heading_level - 1
                                };
                                dirty = true;
                            }
                            if tool_chip(ui, "→", false).tip("Demote").clicked() {
                                props.heading_level = (props.heading_level + 1).min(3);
                                dirty = true;
                            }
                        }
                        DocBlock::Table(t) => {
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "[Table: {} ({}×{})]",
                                    &[&t.caption, &t.rows.len(), &t.col_count()],
                                ))
                                .size(12.0)
                                .color(accent_ink()),
                            );
                        }
                        DocBlock::Image { caption, .. } => {
                            ui.label(
                                RichText::new(crate::i18n::fill("[Image: {caption}]", &[&caption]))
                                    .size(12.0)
                                    .color(accent_ink()),
                            );
                        }
                        DocBlock::Equation { latex, .. } => {
                            ui.label(
                                RichText::new(crate::i18n::fill("[Equation: {latex}]", &[&latex]))
                                    .size(12.0)
                                    .family(mono_family())
                                    .color(accent_ink()),
                            );
                        }
                        DocBlock::Chart(c) => {
                            ui.label(
                                RichText::new(crate::i18n::fill("[Chart: {}]", &[&c.title]))
                                    .size(12.0)
                                    .color(accent_ink()),
                            );
                        }
                        DocBlock::SmartArt(s) => {
                            ui.label(
                                RichText::new(crate::i18n::fill("[SmartArt: {}]", &[&s.title]))
                                    .size(12.0)
                                    .color(accent_ink()),
                            );
                        }
                        DocBlock::WordArt(w) => {
                            ui.label(
                                RichText::new(crate::i18n::fill("[WordArt: {}]", &[&w.text]))
                                    .size(12.0)
                                    .strong()
                                    .color(accent_ink()),
                            );
                        }
                        DocBlock::FormControl(f) => {
                            ui.label(
                                RichText::new(crate::i18n::fill("[Field: {}]", &[&f.label]))
                                    .size(12.0)
                                    .color(accent_ink()),
                            );
                        }
                        DocBlock::PageBreak { .. } => {
                            ui.label(
                                RichText::new(crate::i18n::say("─── Page Break ───"))
                                    .size(11.0)
                                    .color(text_muted()),
                            );
                        }
                        DocBlock::SectionBreak { next_page, .. } => {
                            ui.label(
                                RichText::new(if *next_page {
                                    crate::i18n::say("═══ Section Break (Next Page) ═══")
                                } else {
                                    crate::i18n::say("═══ Section Break (Continuous) ═══")
                                })
                                .size(11.0)
                                .color(accent_ink()),
                            );
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if bi + 1 < word_data.blocks.len() && tool_chip(ui, "↓", false).clicked()
                        {
                            move_req = Some((bi, 1));
                        }
                        if bi > 0 && tool_chip(ui, "↑", false).clicked() {
                            move_req = Some((bi, -1));
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
    if let Some((idx, d)) = move_req
        && word_data.move_block(idx, d).is_some()
    {
        dirty = true;
    }
    dirty
}
