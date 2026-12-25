//! Interactive inline WordCraft tables, charts, form controls, SmartArt, and WordArt.

use crate::engine::wordcraft::ChartKind;
use crate::engine::wordcraft::DocChart;
use crate::engine::wordcraft::DocFormControl;
use crate::engine::wordcraft::DocSmartArt;
use crate::engine::wordcraft::DocTable;
use crate::engine::wordcraft::DocTableStyle;
use crate::engine::wordcraft::DocWordArt;
use crate::engine::wordcraft::FormControlKind;
use crate::engine::wordcraft::SmartArtKind;
use crate::engine::wordcraft::WordArtStyle;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::theme::*;
use crate::ui::widgets::tool_chip;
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
use egui::pos2;
use egui::vec2;

/// An object on the page: bare paper at rest, an accent outline while it is being edited.
/// `body` gets `true` once the object has been clicked, which is when its tools appear.
pub(super) fn page_object(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    read_only: bool,
    margin: Margin,
    body: impl FnOnce(&mut Ui, bool),
) {
    let id = ui.scope_id().with(("page_object", salt));
    let active = !read_only && ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let line = if active {
        accent_color().gamma_multiply(0.6)
    } else {
        Color32::TRANSPARENT
    };
    let resp = Frame::new()
        .corner_radius(CornerRadius::same(4))
        .inner_margin(margin)
        .stroke(Stroke::new(1.0_f32, line))
        .show(ui, |ui| body(ui, active))
        .response;
    // Decided on release, so the tools never slide under a click that is still in progress.
    if !read_only
        && let Some(pos) = ui.input(|i| {
            i.pointer
                .any_click()
                .then(|| i.pointer.interact_pos())
                .flatten()
        })
    {
        let now = resp.rect.contains(pos) && ui.clip_rect().contains(pos);
        if now != active {
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint();
        }
    }
}

/// Renders ONE structured editable Word Grid Table (or a mid-table split page slice with repeating header row 0!).
pub fn render_inline_table(
    ui: &mut Ui,
    tbl: &mut DocTable,
    row_range: Option<(usize, usize)>,
    read_only: bool,
    delete_out: &mut bool,
) -> bool {
    // Fixed ids: the tools appearing must not cost the clicked field its focus.
    let base = ui.scope_id().with(("table_edit", tbl.id));
    tbl.ensure_grid_invariants();
    let mut dirty = false;
    let border_col = match tbl.style {
        DocTableStyle::Minimal => border_subtle().gamma_multiply(0.45),
        DocTableStyle::Accent => accent_color().gamma_multiply(0.45),
        _ => border_subtle(),
    };
    let sel_key = ui.scope_id().with(("wc_tbl_sel_cell", tbl.id));
    let mut sel_cell = ui
        .ctx()
        .data(|d| d.get_temp::<(usize, usize)>(sel_key))
        .unwrap_or((0, 0));

    let part = row_range.map_or(0, |(a, _)| a);
    page_object(
        ui,
        ("table", tbl.id, part),
        read_only,
        Margin::same(4),
        |ui, active| {
            ui.horizontal_wrapped(|ui| {
                if read_only {
                    ui.label(
                        RichText::new(&tbl.caption)
                            .size(12.0)
                            .strong()
                            .color(text_primary()),
                    );
                } else {
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut tbl.caption)
                                .id(base.with(("caption", part)))
                                .frame(egui::Frame::NONE)
                                .desired_width(132.0)
                                .font(FontId::new(12.0, semibold_family())),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    if active {
                        if tool_chip(ui, "+ Row", false).clicked() {
                            tbl.add_row();
                            dirty = true;
                        }
                        if tbl.rows.len() > 1 && tool_chip(ui, "− Row", false).clicked() {
                            tbl.delete_last_row();
                            dirty = true;
                        }
                        if tool_chip(ui, "+ Col", false).clicked() {
                            tbl.add_col();
                            dirty = true;
                        }
                        if tbl.col_count() > 1 && tool_chip(ui, "− Col", false).clicked() {
                            tbl.delete_last_col();
                            dirty = true;
                        }
                        if tool_chip(ui, "Merge →", false)
                            .on_hover_text("Merge right")
                            .clicked()
                            && tbl.merge_right(sel_cell.0, sel_cell.1)
                        {
                            dirty = true;
                        }
                        if tool_chip(ui, "Merge ↓", false)
                            .on_hover_text("Merge vertically down (vMerge)")
                            .clicked()
                            && tbl.merge_down(sel_cell.0, sel_cell.1)
                        {
                            dirty = true;
                        }
                        if (tbl.span_at(sel_cell.0, sel_cell.1) > 1
                            || tbl.row_span_at(sel_cell.0, sel_cell.1) > 1)
                            && tool_chip(ui, "Split", false).clicked()
                            && tbl.split_cell(sel_cell.0, sel_cell.1)
                        {
                            dirty = true;
                        }
                        if tool_chip(ui, "W−", false)
                            .on_hover_text("Narrow column")
                            .clicked()
                        {
                            tbl.adjust_col_weight(sel_cell.1, -0.25);
                            dirty = true;
                        }
                        if tool_chip(ui, "W+", false)
                            .on_hover_text("Widen column")
                            .clicked()
                        {
                            tbl.adjust_col_weight(sel_cell.1, 0.25);
                            dirty = true;
                        }
                        if tool_chip(ui, tbl.style.label(), false).clicked() {
                            tbl.style = match tbl.style {
                                DocTableStyle::Modern => DocTableStyle::Grid,
                                DocTableStyle::Grid => DocTableStyle::Minimal,
                                DocTableStyle::Minimal => DocTableStyle::Accent,
                                DocTableStyle::Accent => DocTableStyle::Modern,
                            };
                            dirty = true;
                        }
                        if tool_chip(ui, "Header", tbl.header_row).clicked() {
                            tbl.header_row = !tbl.header_row;
                            dirty = true;
                        }
                        if dark_icon_button(ui, IconKind::Trash, false, "Delete table", 22.0)
                            .clicked()
                        {
                            *delete_out = true;
                        }
                    }
                }
            });
            ui.add_space(6.0);
            let cols = tbl.col_count().max(1);
            let w_sum: f32 = tbl.col_weights.iter().sum::<f32>().max(0.1);
            let total_w = ui.available_width().max(160.0);
            let row_cnt = tbl.rows.len();
            let (r_start, r_end) =
                row_range.map_or((0, row_cnt), |(a, b)| (a.min(row_cnt), b.min(row_cnt)));
            let mut visible_rows: Vec<(usize, bool)> = Vec::with_capacity((r_end - r_start) + 1);
            // Repeat header row 0 automatically on continuation pages!
            if r_start > 0 && tbl.header_row && row_cnt > 0 {
                visible_rows.push((0, true));
            }
            for ri in r_start..r_end {
                visible_rows.push((ri, false));
            }
            if r_start > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} (continued · rows {}–{})",
                        tbl.caption,
                        r_start + 1,
                        r_end
                    ))
                    .size(10.5)
                    .italics()
                    .color(text_muted()),
                );
                ui.add_space(2.0);
            }
            // Cells share their edges, as in a printed table.
            ui.spacing_mut().item_spacing.y = 0.0;
            for (ri, is_repeated_hdr) in visible_rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for ci in 0..cols {
                        let span = tbl.span_at(ri, ci);
                        if span == 0 {
                            continue;
                        }
                        let rspan = tbl.row_span_at(ri, ci);
                        let span_end = (ci + span as usize).min(cols);
                        let w_frac: f32 = tbl.col_weights[ci..span_end].iter().sum::<f32>() / w_sum;
                        let cell_w = (total_w * w_frac).max(48.0);
                        let is_hdr = ri == 0 && tbl.header_row;
                        let is_sel = active && sel_cell == (ri, ci);
                        let bg = if rspan == 0 {
                            fill_soft().gamma_multiply(0.28)
                        } else if is_hdr {
                            if tbl.style == DocTableStyle::Accent {
                                accent_color().gamma_multiply(0.18)
                            } else {
                                fill_soft()
                            }
                        } else if tbl.banded_rows && ri % 2 == 1 {
                            fill_soft().gamma_multiply(0.45)
                        } else {
                            Color32::TRANSPARENT
                        };
                        Frame::new()
                            .fill(bg)
                            .inner_margin(Margin::symmetric(8, 4))
                            .stroke(Stroke::new(
                                if is_sel { 1.4_f32 } else { 1.0_f32 },
                                if is_sel {
                                    accent_color()
                                } else {
                                    border_col.gamma_multiply(0.75)
                                },
                            ))
                            .show(ui, |ui| {
                                ui.set_width((cell_w - 16.0).max(32.0));
                                if rspan == 0 {
                                    ui.label(
                                        RichText::new("↳ merged")
                                            .size(10.0)
                                            .italics()
                                            .color(text_muted()),
                                    );
                                } else {
                                    let is_formula = tbl.rows[ri][ci].trim().starts_with('=');
                                    let computed = if is_formula {
                                        Some(tbl.display_cell(ri, ci))
                                    } else {
                                        None
                                    };
                                    if read_only || is_repeated_hdr {
                                        let txt = computed
                                            .as_deref()
                                            .unwrap_or(tbl.rows[ri][ci].as_str());
                                        let rt = if is_repeated_hdr {
                                            RichText::new(txt)
                                                .size(12.0)
                                                .strong()
                                                .color(text_primary())
                                        } else {
                                            RichText::new(txt).size(12.0).color(text_primary())
                                        };
                                        ui.label(rt);
                                    } else {
                                        let resp = ui.add(
                                            crate::ui::theme::line_edit(&mut tbl.rows[ri][ci])
                                                .id(base.with((ri, ci)))
                                                .frame(egui::Frame::NONE)
                                                .desired_width((cell_w - 20.0).max(28.0))
                                                .align(egui::Align2::LEFT_CENTER)
                                                .font(if is_hdr {
                                                    FontId::new(12.0, semibold_family())
                                                } else {
                                                    FontId::proportional(12.0)
                                                })
                                                .hint_text(if !is_sel {
                                                    ""
                                                } else if ri > 0 {
                                                    "=SUM(ABOVE)"
                                                } else {
                                                    "Header"
                                                }),
                                        );
                                        if resp.has_focus() || resp.clicked() {
                                            sel_cell = (ri, ci);
                                        }
                                        if resp.changed() {
                                            dirty = true;
                                        }
                                        if let Some(val) = computed {
                                            ui.label(
                                                RichText::new(format!("= {val}"))
                                                    .size(10.5)
                                                    .family(mono_family())
                                                    .color(accent_color()),
                                            );
                                        }
                                    }
                                }
                            });
                    }
                });
            }
        },
    );
    ui.ctx().data_mut(|d| d.insert_temp(sel_key, sel_cell));
    dirty
}

/// Renders an interactive Vector Chart (`Bar`, `Line`, `Pie`) with inline data editing (Insert > Chart).
pub fn render_inline_chart(
    ui: &mut Ui,
    ch: &mut DocChart,
    read_only: bool,
    delete_out: &mut bool,
) -> bool {
    // Fixed ids: the tools appearing must not cost the clicked field its focus.
    let base = ui.scope_id().with(("chart_edit", ch.id));
    let mut dirty = false;
    page_object(
        ui,
        ("chart", ch.id),
        read_only,
        Margin::same(4),
        |ui, active| {
            ui.horizontal_wrapped(|ui| {
                if read_only {
                    ui.label(
                        RichText::new(&ch.title)
                            .size(12.5)
                            .strong()
                            .color(text_primary()),
                    );
                } else {
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut ch.title)
                                .id(base.with("title"))
                                .frame(egui::Frame::NONE)
                                .desired_width(180.0)
                                .font(FontId::new(12.5, semibold_family())),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    if active {
                        for k in ChartKind::ALL {
                            if tool_chip(ui, k.label(), ch.kind == k).clicked() {
                                ch.kind = k;
                                dirty = true;
                            }
                        }
                        if ch.values.len() < 8 && tool_chip(ui, "+ Point", false).clicked() {
                            let n = ch.values.len() + 1;
                            ch.categories.push(format!("Item {n}"));
                            ch.values.push(50.0);
                            dirty = true;
                        }
                        if dark_icon_button(ui, IconKind::Trash, false, "Delete chart", 22.0)
                            .clicked()
                        {
                            *delete_out = true;
                        }
                    }
                }
            });
            ui.add_space(6.0);

            let (plot_r, _) = ui
                .allocate_exact_size(vec2(ui.available_width().max(180.0), 132.0), Sense::hover());
            let p = ui.painter();
            let ac = accent_color();
            let max_v = ch.values.iter().copied().fold(1.0_f64, f64::max).max(1e-6);
            let n = ch.values.len().max(1);
            let inner = plot_r.shrink2(vec2(16.0, 18.0));

            match ch.kind {
                ChartKind::Bar => {
                    let slot = inner.width() / n as f32;
                    for (i, &val) in ch.values.iter().enumerate() {
                        let frac = (val.max(0.0) / max_v) as f32;
                        let bh = (frac * (inner.height() - 18.0)).max(3.0);
                        let bx = inner.left() + i as f32 * slot + slot * 0.2;
                        let bw = (slot * 0.6).max(8.0);
                        let br = Rect::from_min_max(
                            pos2(bx, inner.bottom() - 14.0 - bh),
                            pos2(bx + bw, inner.bottom() - 14.0),
                        );
                        p.rect_filled(br, CornerRadius::same(4), ac.gamma_multiply(0.88));
                        if let Some(cat) = ch.categories.get(i) {
                            p.text(
                                pos2(br.center().x, inner.bottom() - 2.0),
                                Align2::CENTER_CENTER,
                                cat,
                                FontId::proportional(10.0),
                                text_secondary(),
                            );
                        }
                    }
                }
                ChartKind::Line => {
                    let step = if n > 1 {
                        inner.width() / (n - 1) as f32
                    } else {
                        0.0
                    };
                    let mut pts = Vec::with_capacity(n);
                    for (i, &val) in ch.values.iter().enumerate() {
                        let frac = (val.max(0.0) / max_v) as f32;
                        let x = inner.left() + i as f32 * step;
                        let y = inner.bottom() - 14.0 - frac * (inner.height() - 18.0);
                        pts.push(pos2(x, y));
                        if let Some(cat) = ch.categories.get(i) {
                            p.text(
                                pos2(x, inner.bottom() - 2.0),
                                Align2::CENTER_CENTER,
                                cat,
                                FontId::proportional(10.0),
                                text_secondary(),
                            );
                        }
                    }
                    if pts.len() >= 2 {
                        p.add(egui::Shape::line(pts.clone(), Stroke::new(2.0_f32, ac)));
                    }
                    for pt in pts {
                        p.circle_filled(pt, 3.5, ac);
                    }
                }
                ChartKind::Pie => {
                    let total: f64 = ch.values.iter().map(|v| v.max(0.0)).sum::<f64>().max(1e-6);
                    let ctr = pos2(inner.left() + inner.height() * 0.6, inner.center().y);
                    let rad = (inner.height() * 0.44).max(24.0);
                    let mut ang = -std::f32::consts::FRAC_PI_2;
                    for (i, &val) in ch.values.iter().enumerate() {
                        let sweep = ((val.max(0.0) / total) as f32) * std::f32::consts::TAU;
                        let segs = ((sweep * 14.0).ceil() as usize).max(3);
                        let mut poly = Vec::with_capacity(segs + 2);
                        poly.push(ctr);
                        for k in 0..=segs {
                            let a = ang + sweep * (k as f32 / segs as f32);
                            poly.push(pos2(ctr.x + rad * a.cos(), ctr.y + rad * a.sin()));
                        }
                        let shade = (1.0 - (i as f32 * 0.14)).clamp(0.32, 1.0);
                        p.add(egui::Shape::convex_polygon(
                            poly,
                            ac.gamma_multiply(shade),
                            Stroke::new(1.0_f32, card_fill()),
                        ));
                        ang += sweep;
                    }
                    let mut ly = inner.top() + 8.0;
                    for (i, cat) in ch.categories.iter().take(5).enumerate() {
                        let v = ch.values.get(i).copied().unwrap_or(0.0);
                        p.text(
                            pos2(ctr.x + rad + 20.0, ly),
                            Align2::LEFT_CENTER,
                            format!("{cat}: {v:.0}"),
                            FontId::proportional(11.0),
                            text_secondary(),
                        );
                        ly += 18.0;
                    }
                }
            }

            if active {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for i in 0..ch.categories.len().min(ch.values.len()) {
                        if ui
                            .add(
                                crate::ui::theme::line_edit(&mut ch.categories[i])
                                    .desired_width(48.0),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                        if ui
                            .add(egui::DragValue::new(&mut ch.values[i]).speed(1.0))
                            .changed()
                        {
                            dirty = true;
                        }
                    }
                });
            }
        },
    );
    dirty
}

/// Renders an interactive MS Word Content Control (`Checkbox`, `Dropdown`, `DatePicker`, `TextField`).
pub fn render_inline_form_control(
    ui: &mut Ui,
    fc: &mut DocFormControl,
    read_only: bool,
    delete_out: &mut bool,
) -> bool {
    let mut dirty = false;
    page_object(
        ui,
        ("form", fc.id),
        read_only,
        Margin::same(4),
        |ui, active| {
            ui.horizontal_wrapped(|ui| {
                if read_only {
                    ui.label(
                        RichText::new(&fc.label)
                            .size(12.0)
                            .strong()
                            .color(text_primary()),
                    );
                } else if ui
                    .add(
                        crate::ui::theme::line_edit(&mut fc.label)
                            .frame(egui::Frame::NONE)
                            .desired_width(120.0)
                            .font(FontId::new(12.0, semibold_family())),
                    )
                    .changed()
                {
                    dirty = true;
                }
                match &mut fc.kind {
                    FormControlKind::Checkbox { checked } => {
                        if ui
                            .add_enabled(!read_only, egui::Checkbox::new(checked, ""))
                            .changed()
                        {
                            dirty = true;
                        }
                    }
                    FormControlKind::Dropdown { options, selected } => {
                        let cur = options
                            .get(*selected)
                            .map(String::as_str)
                            .unwrap_or("Select…");
                        if read_only {
                            ui.label(RichText::new(cur).size(12.0).color(text_secondary()));
                        } else {
                            let items: Vec<(usize, &str)> = options
                                .iter()
                                .enumerate()
                                .map(|(i, s)| (i, s.as_str()))
                                .collect();
                            if crate::ui::widgets::dropdown_sized(
                                ui,
                                ("wc_fc_dd", fc.id),
                                cur,
                                selected,
                                &items,
                                148.0,
                            ) {
                                dirty = true;
                            }
                        }
                    }
                    FormControlKind::DatePicker { iso_date } => {
                        if ui
                            .add_enabled(
                                !read_only,
                                crate::ui::theme::line_edit(iso_date)
                                    .hint_text("YYYY-MM-DD")
                                    .desired_width(104.0),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                    }
                    FormControlKind::TextField { value, placeholder } => {
                        if ui
                            .add_enabled(
                                !read_only,
                                crate::ui::theme::line_edit(value)
                                    .hint_text(placeholder.as_str())
                                    .desired_width(200.0),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                    }
                }
                if active
                    && dark_icon_button(ui, IconKind::Trash, false, "Remove control", 22.0)
                        .clicked()
                {
                    *delete_out = true;
                }
            });
        },
    );
    dirty
}

/// Renders an interactive Vector SmartArt diagram (`Process`, `Cycle`, `Hierarchy`, `Matrix`).
pub fn render_inline_smartart(
    ui: &mut Ui,
    sa: &mut DocSmartArt,
    read_only: bool,
    delete_out: &mut bool,
) -> bool {
    // Fixed ids: the tools appearing must not cost the clicked field its focus.
    let base = ui.scope_id().with(("smartart_edit", sa.id));
    let mut dirty = false;
    page_object(
        ui,
        ("smartart", sa.id),
        read_only,
        Margin::same(4),
        |ui, active| {
            ui.horizontal_wrapped(|ui| {
                if read_only {
                    ui.label(
                        RichText::new(&sa.title)
                            .size(12.5)
                            .strong()
                            .color(text_primary()),
                    );
                } else {
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut sa.title)
                                .id(base.with("title"))
                                .frame(egui::Frame::NONE)
                                .desired_width(112.0)
                                .font(FontId::new(12.5, semibold_family())),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    if active {
                        for k in SmartArtKind::ALL {
                            if tool_chip(ui, k.label(), sa.kind == k).clicked() {
                                sa.kind = k;
                                dirty = true;
                            }
                        }
                        if sa.nodes.len() < 6 && tool_chip(ui, "+ Node", false).clicked() {
                            sa.nodes.push(format!("Step {}", sa.nodes.len() + 1));
                            dirty = true;
                        }
                        if sa.nodes.len() > 2 && tool_chip(ui, "− Node", false).clicked() {
                            sa.nodes.pop();
                            dirty = true;
                        }
                        if dark_icon_button(ui, IconKind::Trash, false, "Delete SmartArt", 22.0)
                            .clicked()
                        {
                            *delete_out = true;
                        }
                    }
                }
            });
            ui.add_space(8.0);
            let ac = accent_color();
            let n = sa.nodes.len().max(1);
            match sa.kind {
                SmartArtKind::Process | SmartArtKind::Cycle => {
                    ui.horizontal_wrapped(|ui| {
                        for (i, node) in sa.nodes.iter_mut().enumerate() {
                            if i > 0 {
                                ui.label(
                                    RichText::new(if sa.kind == SmartArtKind::Cycle {
                                        "↻"
                                    } else {
                                        "→"
                                    })
                                    .size(14.0)
                                    .strong()
                                    .color(ac),
                                );
                            }
                            Frame::new()
                                .fill(ac.gamma_multiply(0.14))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 8))
                                .stroke(Stroke::new(1.0_f32, ac.gamma_multiply(0.45)))
                                .show(ui, |ui| {
                                    if read_only {
                                        ui.label(
                                            RichText::new(node.as_str())
                                                .size(12.0)
                                                .strong()
                                                .color(text_primary()),
                                        );
                                    } else if ui
                                        .add(
                                            crate::ui::theme::line_edit(node)
                                                .id(base.with(("node", i)))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(84.0)
                                                .align(egui::Align2::LEFT_CENTER)
                                                .font(FontId::new(12.0, semibold_family())),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }
                                });
                        }
                    });
                }
                SmartArtKind::Hierarchy => {
                    if let Some(root_lbl) = sa.nodes.first_mut() {
                        ui.vertical_centered(|ui| {
                            Frame::new()
                                .fill(ac.gamma_multiply(0.20))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(16, 8))
                                .stroke(Stroke::new(1.2_f32, ac))
                                .show(ui, |ui| {
                                    if read_only {
                                        ui.label(
                                            RichText::new(root_lbl.as_str()).size(12.5).strong(),
                                        );
                                    } else if ui
                                        .add(
                                            crate::ui::theme::line_edit(root_lbl)
                                                .id(base.with(("node", 0_usize)))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(120.0)
                                                .font(FontId::new(12.5, semibold_family())),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }
                                });
                        });
                        ui.add_space(6.0);
                    }
                    if n > 1 {
                        ui.columns((n - 1).min(4), |cols| {
                            for (ci, node) in sa.nodes.iter_mut().skip(1).take(4).enumerate() {
                                Frame::new()
                                    .fill(fill_soft())
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(8))
                                    .stroke(Stroke::new(1.0_f32, border_subtle()))
                                    .show(&mut cols[ci], |ui| {
                                        if read_only {
                                            ui.label(RichText::new(node.as_str()).size(11.5));
                                        } else if ui
                                            .add(
                                                crate::ui::theme::line_edit(node)
                                                    .id(base.with(("node", ci + 1)))
                                                    .frame(egui::Frame::NONE)
                                                    .desired_width(f32::INFINITY),
                                            )
                                            .changed()
                                        {
                                            dirty = true;
                                        }
                                    });
                            }
                        });
                    }
                }
                SmartArtKind::Matrix => {
                    ui.columns(2, |cols| {
                        for (i, node) in sa.nodes.iter_mut().enumerate() {
                            Frame::new()
                                .fill(ac.gamma_multiply(0.10 + (i % 2) as f32 * 0.06))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(8))
                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                .show(&mut cols[i % 2], |ui| {
                                    if read_only {
                                        ui.label(RichText::new(node.as_str()).size(12.0).strong());
                                    } else if ui
                                        .add(
                                            crate::ui::theme::line_edit(node)
                                                .id(base.with(("node", i)))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(f32::INFINITY),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }
                                });
                            cols[i % 2].add_space(4.0);
                        }
                    });
                }
            }
        },
    );
    dirty
}

/// Renders styled WordArt typographic display text (`Shadow`, `Outline`, `Banner`, `Editorial`).
pub fn render_inline_wordart(
    ui: &mut Ui,
    wa: &mut DocWordArt,
    read_only: bool,
    delete_out: &mut bool,
) -> bool {
    let mut dirty = false;
    let ac = accent_color();
    let fill = match wa.style {
        WordArtStyle::AccentBanner => ac.gamma_multiply(0.16),
        _ => Color32::TRANSPARENT,
    };
    let stroke = match wa.style {
        WordArtStyle::Outline => Stroke::new(1.5_f32, ac),
        WordArtStyle::AccentBanner => Stroke::new(1.0_f32, ac.gamma_multiply(0.55)),
        _ => Stroke::NONE,
    };
    page_object(
        ui,
        ("wordart", wa.id),
        read_only,
        Margin::same(4),
        |ui, active| {
            Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .stroke(stroke)
                .show(ui, |ui| {
                    let sz = f32::from(wa.size_pt.clamp(16, 48));
                    let (r, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), sz * 1.45), Sense::hover());
                    let font = FontId::new(sz, semibold_family());
                    if wa.style == WordArtStyle::Shadow {
                        ui.painter().text(
                            r.center() + vec2(2.0, 2.5),
                            Align2::CENTER_CENTER,
                            &wa.text,
                            font.clone(),
                            Color32::from_black_alpha(64),
                        );
                    }
                    let fg = match wa.style {
                        WordArtStyle::EditorialSerif => text_primary(),
                        _ => ac,
                    };
                    ui.painter()
                        .text(r.center(), Align2::CENTER_CENTER, &wa.text, font, fg);
                    if active {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(
                                    crate::ui::theme::line_edit(&mut wa.text)
                                        .desired_width(200.0)
                                        .hint_text("WordArt text…"),
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                            for st in WordArtStyle::ALL {
                                if tool_chip(ui, st.label(), wa.style == st).clicked() {
                                    wa.style = st;
                                    dirty = true;
                                }
                            }
                            if dark_icon_button(ui, IconKind::Trash, false, "Delete WordArt", 22.0)
                                .clicked()
                            {
                                *delete_out = true;
                            }
                        });
                    }
                });
        },
    );
    dirty
}
