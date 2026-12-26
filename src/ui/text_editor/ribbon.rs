//! Word ribbon toolbar, formatting inspector panel, and Find & Replace bar.

use super::Act;
use super::PALETTE;
use super::rgb_c32;
use super::session::EditorSession;
use super::session::FontBook;
use super::{CATALOG, ParaStyle};
use crate::engine::richtext::*;
use crate::ui::motion;
use crate::ui::surfaces::OrGlass as _;
use crate::ui::theme::*;
use egui::Align;
use egui::Color32;
use egui::CornerRadius;
use egui::Frame;
use egui::Key;
use egui::Margin;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use egui::epaint::text::FontId;
use std::sync::Arc;

#[path = "ribbon_tabs.rs"]
mod tabs;

// ------------------------------------------------------------------------------------------
// Ribbon (MS Word 2026 Fluent 2 Styling)
// ------------------------------------------------------------------------------------------

/// Fluent 2 Word 2026 floating ribbon surface fill.
#[inline]
fn word_ribbon_surface() -> Color32 {
    if is_dark() {
        Color32::from_gray(41)
    } else {
        Color32::from_rgb(255, 255, 255)
    }
}

/// Elevated MS Word 2026 Fluent 2 popover anchored below a ribbon button, with screen-edge
/// clamping, `Escape` dismissal, and click-outside closing.
fn word_popover(
    ui: &mut Ui,
    pid: egui::Id,
    anchor: egui::Rect,
    trigger_clicked: bool,
    close_on_inside_click: bool,
    min_width: f32,
    add_body: impl FnOnce(&mut Ui, &mut bool),
) {
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(pid)).unwrap_or(false);
    if trigger_clicked {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(pid, open));
    }
    if !open {
        return;
    }
    let mut close_now = false;
    let pop = egui::Area::new(pid.with("popover"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor.left_bottom() + Vec2::new(0.0, 4.0))
        .constrain_to(ui.ctx().content_rect().shrink(8.0))
        .show(ui.ctx(), |ui| {
            crate::ui::surfaces::frame(
                ui,
                10,
                crate::ui::surfaces::Elevation::Popover,
                Margin::same(8),
                |ui| {
                    if min_width > 0.0 {
                        ui.set_min_width(min_width);
                    }
                    add_body(ui, &mut close_now);
                },
            );
        });
    // Not on the opening click: a new popover's first-frame rect can cover its own button.
    let inside_click = close_on_inside_click
        && !trigger_clicked
        && ui.ctx().input(|i| i.pointer.primary_clicked())
        && ui
            .ctx()
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| pop.response.rect.contains(p));
    if close_now
        || inside_click
        || ui.ctx().input(|i| i.key_pressed(Key::Escape))
        || (pop.response.clicked_elsewhere() && !trigger_clicked)
    {
        ui.ctx().data_mut(|d| d.insert_temp(pid, false));
    }
}

/// Compact 24 px Fluent 2 ribbon dropdown matching MS Word 2026 Font/Size/Style pickers.
fn word_ribbon_dropdown<T: PartialEq + Copy>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    selected_label: &str,
    value: &mut T,
    items: &[(T, &str)],
    width: f32,
    tooltip: &str,
) -> bool {
    let dd_id = ui.make_persistent_id(id_salt);
    let open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(dd_id))
        .unwrap_or(false);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(44.0), 24.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let wb = document_accent();
    let fill = if open {
        wb.gamma_multiply(0.12)
    } else if resp.hovered() {
        fill_soft()
    } else if is_dark() {
        Color32::from_rgb(38, 38, 38)
    } else {
        Color32::from_rgb(250, 250, 251)
    };
    let border = if open {
        wb.gamma_multiply(0.75)
    } else if is_dark() {
        Color32::from_white_alpha(24)
    } else {
        Color32::from_rgb(212, 212, 216)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let label_clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 7.0, rect.top()),
        egui::pos2((rect.right() - 18.0).max(rect.left() + 7.0), rect.bottom()),
    );
    ui.painter().with_clip_rect(label_clip).text(
        egui::pos2(rect.left() + 7.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        selected_label,
        FontId::proportional(11.5),
        text_primary(),
    );
    crate::ui::icons::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(
            egui::pos2(rect.right() - 9.5, rect.center().y),
            Vec2::splat(9.5),
        ),
        if open {
            crate::ui::icons::IconKind::ChevronUp
        } else {
            crate::ui::icons::IconKind::ChevronDown
        },
        text_secondary(),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::ComboBox,
            ui.is_enabled(),
            format!("{tooltip}: {selected_label}"),
        )
    });
    let clicked = resp.on_hover_text(tooltip).clicked();
    if clicked {
        ui.ctx().data_mut(|d| d.insert_temp(dd_id, !open));
    }
    let mut changed = false;
    if open {
        let mut picked = false;
        let pop = egui::Area::new(dd_id.with("popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + Vec2::new(0.0, 4.0))
            .constrain_to(ui.ctx().content_rect().shrink(8.0))
            .show(ui.ctx(), |ui| {
                crate::ui::surfaces::frame(
                    ui,
                    10,
                    crate::ui::surfaces::Elevation::Popover,
                    Margin::same(4),
                    |ui| {
                        ui.set_min_width(width.max(124.0));
                        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for (idx, &(v, lbl)) in items.iter().enumerate() {
                                let on = v == *value;
                                if crate::ui::widgets::menu_item(
                                    ui,
                                    idx == 0,
                                    None,
                                    lbl,
                                    None,
                                    crate::ui::widgets::Trail::Check(on),
                                )
                                .clicked()
                                {
                                    if !on {
                                        *value = v;
                                        changed = true;
                                    }
                                    picked = true;
                                }
                            }
                        });
                    },
                );
            });
        if picked
            || ui.ctx().input(|i| i.key_pressed(Key::Escape))
            || (pop.response.clicked_elsewhere() && !clicked)
        {
            ui.ctx().data_mut(|d| d.insert_temp(dd_id, false));
        }
    }
    changed
}

/// Compact Word ribbon icon button (24 px, selectable).
pub(super) fn ribbon_icon(
    ui: &mut Ui,
    icon: crate::ui::icons::IconKind,
    selected: bool,
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, BTN_H), Sense::click());
    let fg = paint_chrome(ui, rect, &resp, selected);
    crate::ui::icons::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
        icon,
        fg,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    with_tip(resp, tip)
}

/// Height of a one-row ribbon control; three rows fill a group body.
const BTN_H: f32 = 24.0;
const BTN_RADIUS: u8 = 4;
const GROUP_BODY_H: f32 = 72.0;

/// Shared button background. Returns the colour for the icon and label.
fn paint_chrome(ui: &Ui, rect: egui::Rect, resp: &egui::Response, selected: bool) -> Color32 {
    let wb = document_accent();
    let hov = crate::ui::motion::hover_fade(ui.ctx(), resp.id.with("rb_hov"), resp.hovered());
    let fill = if resp.is_pointer_button_down_on() {
        fill_control()
    } else if selected {
        wb.gamma_multiply(0.14 + 0.06 * hov)
    } else {
        fill_soft().gamma_multiply(hov)
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, wb.gamma_multiply(0.40))
    } else if resp.has_focus() {
        Stroke::new(1.0_f32, wb)
    } else {
        Stroke::NONE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(BTN_RADIUS),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if selected { wb } else { text_primary() }
}

fn with_tip(resp: egui::Response, tip: &str) -> egui::Response {
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// A text-only toggle in the ribbon and its header.
pub(super) fn word_chip(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    word_small_btn(ui, None, label, selected, "")
}

/// Compact Word typographic button (24 px): B bold, I italic, U underline, S strike, x₂ / x².
pub(super) fn glyph_btn(ui: &mut Ui, kind: u8, selected: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BTN_H), Sense::click());
    let col = paint_chrome(ui, rect, &resp, selected);
    let p = ui.painter();
    let c = rect.center();
    let big = FontId::new(13.5, crate::ui::theme::semibold_family());
    match kind {
        0 => {
            p.text(c, egui::Align2::CENTER_CENTER, "B", big, col);
        }
        1 => {
            let mut job = egui::text::LayoutJob::default();
            job.append(
                "I",
                0.0,
                egui::text::TextFormat {
                    font_id: FontId::new(13.5, egui::FontFamily::Proportional),
                    color: col,
                    italics: true,
                    ..Default::default()
                },
            );
            let g = ui.fonts_mut(|f| f.layout_job(job));
            p.galley(c - g.size() * 0.5, g, col);
        }
        2 => {
            p.text(
                c - Vec2::new(0.0, 1.0),
                egui::Align2::CENTER_CENTER,
                "U",
                FontId::new(13.0, egui::FontFamily::Proportional),
                col,
            );
            p.hline(c.x - 4.0..=c.x + 4.0, c.y + 7.0, Stroke::new(1.3_f32, col));
        }
        3 => {
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "S",
                FontId::new(13.0, egui::FontFamily::Proportional),
                col,
            );
            p.hline(c.x - 5.0..=c.x + 5.0, c.y, Stroke::new(1.3_f32, col));
        }
        4 => {
            p.text(
                c - Vec2::new(2.5, 1.0),
                egui::Align2::CENTER_CENTER,
                "x",
                FontId::new(13.0, egui::FontFamily::Proportional),
                col,
            );
            p.text(
                c + Vec2::new(4.5, 4.0),
                egui::Align2::CENTER_CENTER,
                "2",
                FontId::new(8.0, egui::FontFamily::Proportional),
                col,
            );
        }
        _ => {
            p.text(
                c - Vec2::new(2.5, -1.0),
                egui::Align2::CENTER_CENTER,
                "x",
                FontId::new(13.0, egui::FontFamily::Proportional),
                col,
            );
            p.text(
                c + Vec2::new(4.5, -4.5),
                egui::Align2::CENTER_CENTER,
                "2",
                FontId::new(8.0, egui::FontFamily::Proportional),
                col,
            );
        }
    }
    resp.on_hover_text(tip)
}

pub(super) fn rbtn(
    ui: &mut Ui,
    label: impl Into<egui::WidgetText>,
    selected: bool,
    tip: &str,
) -> egui::Response {
    ui.add(
        egui::Button::new(label)
            .selected(selected)
            .min_size(Vec2::new(30.0, 28.0))
            .corner_radius(8),
    )
    .on_hover_text(tip)
}

pub(super) fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(title)
            .size(11.5)
            .family(crate::ui::theme::semibold_family())
            .color(text_secondary()),
    );
    ui.add_space(2.0);
}

pub(super) fn swatches(ui: &mut Ui, current: u32, none_label: &str, out: &mut Option<u32>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(3.0);
        for c in PALETTE.iter() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            let v = rgb_u32(*c);
            ui.painter().rect_filled(rect, 6.0, rgb_c32(*c));
            ui.painter().rect_stroke(
                rect,
                6.0,
                Stroke::new(1.0_f32, Color32::from_black_alpha(46)),
                egui::StrokeKind::Inside,
            );
            if current == v {
                ui.painter().rect_stroke(
                    rect.expand(1.5),
                    7.0,
                    Stroke::new(2.0_f32, text_primary()),
                    egui::StrokeKind::Outside,
                );
            } else if resp.hovered() {
                ui.painter().rect_stroke(
                    rect,
                    6.0,
                    Stroke::new(2.0_f32, accent_color()),
                    egui::StrokeKind::Outside,
                );
            }
            if resp.clicked() {
                *out = Some(v);
            }
        }
        if ui
            .add(egui::Button::new(RichText::new(none_label).size(11.0)).corner_radius(8))
            .clicked()
        {
            *out = Some(0);
        }
        let mut c = if current == 0 {
            Color32::BLACK
        } else {
            rgb_c32(u32_rgb(current))
        };
        if egui::color_picker::color_edit_button_srgba(
            ui,
            &mut c,
            egui::color_picker::Alpha::Opaque,
        )
        .changed()
        {
            *out = Some(rgb_u32([c.r(), c.g(), c.b()]));
        }
    });
}

pub(super) fn word_small_btn(
    ui: &mut Ui,
    icon: Option<crate::ui::icons::IconKind>,
    label: &str,
    selected: bool,
    tip: &str,
) -> egui::Response {
    let text_w = ui
        .painter()
        .layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(11.5),
            text_primary(),
        )
        .size()
        .x;
    let w = (text_w + if icon.is_some() { 32.0 } else { 16.0 }).clamp(28.0, 160.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fg = paint_chrome(ui, rect, &resp, selected);
        let mut x = rect.left() + 8.0;
        if let Some(ic) = icon {
            crate::ui::icons::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(x + 7.0, rect.center().y),
                    Vec2::splat(14.0),
                ),
                ic,
                fg,
            );
            x += 18.0;
        } else {
            x = rect.center().x - text_w * 0.5;
        }
        ui.painter().text(
            egui::pos2(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(11.5),
            fg,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    with_tip(resp, tip)
}

/// Interactive Microsoft Word hover-to-size visual Table Grid picker (up to 6×6).
fn word_table_grid_picker(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    button: impl FnOnce(&mut Ui, bool) -> egui::Response,
) -> Option<(usize, usize)> {
    let pid = ui.make_persistent_id(id_salt);
    let open = ui.ctx().data(|d| d.get_temp::<bool>(pid)).unwrap_or(false);
    let resp = button(ui, open);
    let mut picked = None;
    word_popover(
        ui,
        pid,
        resp.rect,
        resp.clicked(),
        false,
        0.0,
        |ui, close_now| {
            let hov_id = pid.with("hov_rc");
            let (mut hr, mut hc) = ui
                .ctx()
                .data(|d| d.get_temp::<(usize, usize)>(hov_id))
                .unwrap_or((3, 3));
            ui.label(
                RichText::new(format!("Insert {hr} × {hc} Table"))
                    .size(11.5)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ui.add_space(4.0);
            let cell = 18.0;
            let gap = 3.0;
            let grid_w = 6.0 * cell + 5.0 * gap;
            let (gr, gresp) = ui.allocate_exact_size(Vec2::splat(grid_w), Sense::click());
            if let Some(p) = gresp.hover_pos() {
                let c =
                    (((p.x - gr.left()) / (cell + gap)).floor() as i32 + 1).clamp(1, 6) as usize;
                let r = (((p.y - gr.top()) / (cell + gap)).floor() as i32 + 1).clamp(1, 6) as usize;
                hr = r;
                hc = c;
                ui.ctx().data_mut(|d| d.insert_temp(hov_id, (hr, hc)));
            }
            let ac = document_accent();
            let idle_stroke = if is_dark() {
                Color32::from_white_alpha(32)
            } else {
                border_subtle()
            };
            for r in 0..6usize {
                for c in 0..6usize {
                    let cr = egui::Rect::from_min_size(
                        egui::pos2(
                            gr.left() + c as f32 * (cell + gap),
                            gr.top() + r as f32 * (cell + gap),
                        ),
                        Vec2::splat(cell),
                    );
                    let active = r < hr && c < hc;
                    ui.painter().rect(
                        cr,
                        CornerRadius::same(2),
                        if active {
                            ac.gamma_multiply(0.28)
                        } else {
                            fill_soft()
                        },
                        Stroke::new(1.0_f32, if active { ac } else { idle_stroke }),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            if gresp.clicked() {
                picked = Some((hr, hc));
                *close_now = true;
            }
        },
    );
    picked
}

pub(super) fn word_ribbon_group(ui: &mut Ui, title: &str, add_body: impl FnOnce(&mut Ui)) {
    word_ribbon_group_with(ui, title, None, add_body);
}

/// A captioned group. `launcher` adds Word's corner button that opens the full settings.
fn word_ribbon_group_with(
    ui: &mut Ui,
    title: &str,
    launcher: Option<&str>,
    add_body: impl FnOnce(&mut Ui),
) -> Option<egui::Response> {
    let mut launched = None;
    // Start a new row when the group, at last frame's width, would not fit on this one.
    let width_id = ui.scope_id().with(("ribbon_group_w", title));
    let last_w = ui.data(|d| d.get_temp::<f32>(width_id)).unwrap_or(0.0);
    let row = ui.max_rect();
    if ui.cursor().min.x > row.left() + 1.0 && ui.cursor().min.x + last_w > row.right() + 0.5 {
        ui.end_row();
    }
    let group = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            let body_resp = ui
                .allocate_ui_with_layout(
                    Vec2::new(0.0, GROUP_BODY_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        // A fixed body height puts every group caption on the same line.
                        ui.set_min_height(GROUP_BODY_H);
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                        ui.spacing_mut().interact_size.y = 24.0;
                        add_body(ui);
                    },
                )
                .response;
            let title_galley = ui.painter().layout_no_wrap(
                title.to_owned(),
                egui::FontId::proportional(10.0),
                text_muted(),
            );
            let corner = if launcher.is_some() { 32.0 } else { 0.0 };
            let lbl_w = body_resp
                .rect
                .width()
                .max(title_galley.size().x + 8.0 + corner);
            let (lbl_rect, _) =
                ui.allocate_exact_size(Vec2::new(lbl_w, 14.0), egui::Sense::hover());
            let pos = egui::pos2(
                lbl_rect.center().x - title_galley.size().x * 0.5,
                lbl_rect.center().y - title_galley.size().y * 0.5,
            );
            ui.painter().galley(pos, title_galley, text_muted());
            if let Some(tip) = launcher {
                let r = egui::Rect::from_center_size(
                    egui::pos2(lbl_rect.right() - 7.0, lbl_rect.center().y),
                    Vec2::splat(14.0),
                );
                let resp = ui.interact(r, ui.scope_id().with(("launcher", title)), Sense::click());
                let fg = paint_chrome(ui, r, &resp, false).gamma_multiply(0.75);
                let line = Stroke::new(1.1_f32, fg);
                let at = |x: f32, y: f32| r.center() + Vec2::new(x, y);
                ui.painter()
                    .line(vec![at(-3.5, 1.0), at(-3.5, -3.5), at(1.0, -3.5)], line);
                ui.painter()
                    .line_segment([at(-1.0, -1.0), at(3.5, 3.5)], line);
                ui.painter()
                    .line(vec![at(3.5, 0.0), at(3.5, 3.5), at(0.0, 3.5)], line);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                launched = Some(with_tip(resp, tip));
            }
        });
        let (sep_rect, _) =
            ui.allocate_exact_size(Vec2::new(6.0, GROUP_BODY_H + 16.0), egui::Sense::hover());
        let x = sep_rect.center().x;
        ui.painter().line_segment(
            [
                egui::pos2(x, sep_rect.top() + 4.0),
                egui::pos2(x, sep_rect.bottom() - 4.0),
            ],
            Stroke::new(1.0_f32, border_subtle()),
        );
    });
    let w = group.response.rect.width();
    if (w - last_w).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(width_id, w));
        ui.ctx().request_repaint();
    }
    launched
}

#[allow(clippy::too_many_arguments)]
pub(super) fn ribbon(
    ui: &mut Ui,
    doc_id: uuid::Uuid,
    doc_title: &str,
    s: &mut EditorSession,
    fb: &FontBook,
    meta: &FlowMeta,
    setup: &mut crate::engine::pagesetup::PageSetup,
    wd: &mut crate::engine::wordcraft::WordDocumentData,
    cur: CharStyle,
    stt_active: bool,
    acts: &mut Vec<Act>,
) -> bool {
    use crate::engine::wordcraft::WordDrawer;

    let mut setup_dirty = false;
    let mut text_btn: Option<egui::Response> = None;
    if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F1)) {
        s.ribbon_collapsed = !s.ribbon_collapsed;
    }
    if ui.input(|i| i.modifiers.alt && !i.modifiers.ctrl && !i.modifiers.mac_cmd) {
        let keys = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (idx, k) in keys.into_iter().enumerate() {
            if ui.input(|i| i.key_pressed(k)) {
                s.ribbon_tab = idx;
            }
        }
    }

    let avail_w = ui.available_width();
    let narrow = avail_w < 860.0;
    let tab_labels = [
        "File",
        "Home",
        "Insert",
        "Design",
        "Layout",
        "References",
        "Mailings",
        "Review",
        "View",
    ];
    s.ribbon_tab = s.ribbon_tab.min(tab_labels.len() - 1);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // Title bar: quick access, document name, search.
        let (bar, _) = ui.allocate_exact_size(Vec2::new(avail_w, 32.0), Sense::hover());
        let title = if doc_title.trim().is_empty() {
            "Untitled document"
        } else {
            doc_title.trim()
        };
        let search_w = 340.0_f32.min(avail_w * 0.34);
        let search_r = egui::Rect::from_center_size(bar.center(), Vec2::new(search_w, 28.0));
        let left_r = egui::Rect::from_min_max(
            bar.min,
            egui::pos2(
                if narrow {
                    bar.right()
                } else {
                    search_r.left() - 12.0
                },
                bar.bottom(),
            ),
        );
        let row = egui::Layout::left_to_right(Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(left_r).layout(row), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (art, tip, act) in [
                (super::ribbon_art::SAVE, "Save (Ctrl+S)", Act::Save),
                (super::ribbon_art::UNDO, "Undo (Ctrl+Z)", Act::Undo),
                (super::ribbon_art::REDO, "Redo (Ctrl+Y)", Act::Redo),
            ] {
                if tabs::icon(ui, art, false, tip) {
                    acts.push(act);
                }
            }
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(12.5)
                        .family(semibold_family())
                        .color(text_primary()),
                )
                .truncate(),
            );
        });
        if !narrow {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(search_r).layout(row),
                |ui| {
                    if tabs::search_box(ui, search_r) {
                        crate::ui::command_palette::toggle(ui.ctx());
                    }
                },
            );
        }
        ui.add_space(4.0);
        // Tab strip, with the document-wide controls on its right.
        let wb = document_accent();
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            let tab_pad = if avail_w < 1000.0 { 14.0 } else { 22.0 };
            let mut tab_rects = [egui::Rect::NOTHING; 9];
            for (idx, lbl) in tab_labels.iter().enumerate() {
                let active = s.ribbon_tab == idx;
                let font = |family| FontId::new(12.5, family);
                // Sized for the bold label, so the strip does not shift when a tab is picked.
                let bold = ui.painter().layout_no_wrap(
                    (*lbl).to_owned(),
                    font(semibold_family()),
                    text_primary(),
                );
                let w = (bold.size().x + tab_pad).ceil();
                let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                tab_rects[idx] = r;
                let hov =
                    motion::hover_fade(ui.ctx(), resp.id.with("rt_hov"), resp.hovered() && !active);
                if hov > 0.01 || resp.has_focus() {
                    let fill = fill_soft().gamma_multiply(hov.max(if resp.has_focus() {
                        1.0
                    } else {
                        0.0
                    }));
                    ui.painter().rect_filled(
                        r.shrink2(Vec2::new(2.0, 3.0)),
                        CornerRadius::same(4),
                        fill,
                    );
                }
                let galley = if active {
                    bold
                } else {
                    ui.painter().layout_no_wrap(
                        (*lbl).to_owned(),
                        font(egui::FontFamily::Proportional),
                        text_primary(),
                    )
                };
                ui.painter()
                    .galley(r.center() - galley.size() * 0.5, galley, text_primary());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, true, active, *lbl)
                });
                if resp.clicked() {
                    s.ribbon_tab = idx;
                    s.ribbon_collapsed = false;
                }
                if resp.double_clicked() {
                    s.ribbon_collapsed = true;
                }
            }
            let active_r = tab_rects[s.ribbon_tab.min(8)];
            let ul_id = egui::Id::unique(("word_tab_ul", doc_id));
            let line_w = (active_r.width() - tab_pad + 4.0).max(16.0);
            let gx = motion::spring_to(
                ui.ctx(),
                ul_id.with("x"),
                active_r.center().x - line_w * 0.5,
                0.22,
                0.92,
            );
            let gw = motion::spring_to(ui.ctx(), ul_id.with("w"), line_w, 0.22, 0.92);
            let line = egui::Rect::from_min_size(
                egui::pos2(gx, active_r.bottom() - 3.0),
                Vec2::new(gw, 2.0),
            );
            ui.painter().rect_filled(line, CornerRadius::same(1), wb);

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (tip, icon) = if s.ribbon_collapsed {
                    (
                        "Show the ribbon (Ctrl+F1)",
                        crate::ui::icons::IconKind::ChevronDown,
                    )
                } else {
                    (
                        "Hide the ribbon (Ctrl+F1)",
                        crate::ui::icons::IconKind::ChevronUp,
                    )
                };
                if ribbon_icon(ui, icon, false, tip).clicked() {
                    s.ribbon_collapsed = !s.ribbon_collapsed;
                }
                let compact = avail_w < 920.0;
                tabs::share_menu(ui, compact, acts);
                setup_dirty |= tabs::mode_menu(ui, compact, s, wd);
                let n = wd.comments.len();
                let label = if n == 0 {
                    "Comments".to_owned()
                } else {
                    format!("Comments ({n})")
                };
                let on = s.wc.drawer == WordDrawer::Comments;
                if tabs::header_btn(
                    ui,
                    super::ribbon_art::COMMENTS,
                    if compact { "" } else { &label },
                    false,
                    on,
                    false,
                    "Show comments",
                )
                .clicked()
                {
                    s.wc.drawer = if on {
                        WordDrawer::None
                    } else {
                        WordDrawer::Comments
                    };
                }
            });
        });

        // Spring slide + collapse animation for MS Word 2026 Fluent ribbon body
        let anim_id = egui::Id::unique(("word_ribbon_anim", doc_id));
        let (mut prev_tab, mut slide_spring, mut collapse_spring) = ui
            .ctx()
            .data(|d| {
                d.get_temp::<(
                    usize,
                    crate::ui::kit_widgets::Spring1D,
                    crate::ui::kit_widgets::Spring1D,
                )>(anim_id)
            })
            .unwrap_or_else(|| {
                (
                    s.ribbon_tab,
                    crate::ui::kit_widgets::Spring1D::new(0.0, 340.0, 28.0),
                    crate::ui::kit_widgets::Spring1D::new(
                        if s.ribbon_collapsed { 0.0 } else { 1.0 },
                        320.0,
                        28.0,
                    ),
                )
            });
        let reduced = crate::ui::motion::reduced(ui.ctx());
        if s.ribbon_tab != prev_tab {
            if !reduced {
                slide_spring.value = if s.ribbon_tab > prev_tab { 26.0 } else { -26.0 };
                slide_spring.velocity = 0.0;
            }
            prev_tab = s.ribbon_tab;
        }
        let dt = ui.ctx().input(|i| i.stable_dt);
        let mut animating = false;
        if reduced {
            slide_spring.value = 0.0;
            collapse_spring.value = if s.ribbon_collapsed { 0.0 } else { 1.0 };
        } else {
            animating |= slide_spring.step(0.0, dt);
            animating |= collapse_spring.step(if s.ribbon_collapsed { 0.0 } else { 1.0 }, dt);
        }
        if animating {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
        ui.ctx()
            .data_mut(|d| d.insert_temp(anim_id, (prev_tab, slide_spring, collapse_spring)));

        let open_t = collapse_spring.value.clamp(0.0, 1.0);
        if open_t > 0.02 {
            ui.add_space(4.0 * open_t);
            Frame::new()
                .fill(word_ribbon_surface())
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 4))
                .stroke(Stroke::new(1.0_f32, border_subtle()))
                .show_or_glass(ui, crate::ui::surfaces::Elevation::Pill, |ui| {
                    let avail_ribbon_w = ui.available_width();
                    ui.set_min_width(avail_ribbon_w);
                    let height_id = egui::Id::unique(("word_ribbon_body_h", doc_id));
                    let content_h = ui
                        .data(|d| d.get_temp::<f32>(height_id))
                        .unwrap_or(GROUP_BODY_H + 16.0);
                    let body_h = (content_h * open_t).max(1.0);
                    let fade_alpha =
                        (1.0 - (slide_spring.value.abs() / 30.0)).clamp(0.35, 1.0) * open_t;
                    ui.allocate_ui_with_layout(
                        Vec2::new(avail_ribbon_w, body_h),
                        egui::Layout::left_to_right(Align::Min),
                        |ui| {
                            ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                            ui.set_opacity(fade_alpha);
                            // Top-aligned wrapping row, so every group starts on the same line.
                            let row_layout =
                                egui::Layout::left_to_right(Align::Min).with_main_wrap(true);
                            let rows = ui.with_layout(row_layout, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                // Otherwise the row starts at last frame's height and a second row keeps growing it.
                                ui.set_row_height(GROUP_BODY_H + 16.0);
                                let mut cx = tabs::Cx {
                                    doc_id,
                                    s: &mut *s,
                                    fb,
                                    meta,
                                    setup: &mut *setup,
                                    wd: &mut *wd,
                                    cur,
                                    dictating: stt_active,
                                    acts: &mut *acts,
                                    dirty: false,
                                    text_btn: None,
                                    width: avail_ribbon_w,
                                };
                                let tab = cx.s.ribbon_tab;
                                tabs::show(ui, tab, &mut cx);
                                setup_dirty |= cx.dirty;
                                text_btn = cx.text_btn;
                            });
                            let h = rows.response.rect.height();
                            if (h - content_h).abs() > 0.5 {
                                ui.data_mut(|d| d.insert_temp(height_id, h));
                                ui.ctx().request_repaint();
                            }
                        },
                    );
                });
        }
    });

    let ctx = ui.ctx().clone();
    let pid = egui::Id::unique(("notesys_text_panel", doc_id));
    let t = motion::tween(
        &ctx,
        pid.with("open"),
        s.panel_open as u8 as f32,
        if s.panel_open { 0.18 } else { 0.10 },
        motion::EASE_OUT,
    );
    let rise = motion::tween_move(
        &ctx,
        pid.with("rise"),
        s.panel_open as u8 as f32,
        if s.panel_open { 0.18 } else { 0.10 },
        motion::EASE_OUT,
    );
    if t > 0.01
        && let Some(btn) = text_btn
    {
        let screen = ctx.content_rect();
        let panel_w = 720.0_f32.min((screen.width() - 32.0).max(280.0));
        let panel_max_h = (screen.height() - btn.rect.bottom() - 28.0).clamp(180.0, 520.0);
        let raw_x = btn.rect.left();
        let clamped_x = raw_x.clamp(
            screen.left() + 12.0,
            (screen.right() - panel_w - 12.0).max(screen.left() + 12.0),
        );
        let pos = egui::pos2(clamped_x, btn.rect.bottom() + 8.0 - 10.0 * (1.0 - rise));
        let area = egui::Area::new(pid)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .interactable(s.panel_open)
            .show(&ctx, |ui| {
                ui.set_opacity(t);
                let pop_stroke = if is_dark() {
                    Color32::from_white_alpha(18)
                } else {
                    Color32::from_black_alpha(18)
                };
                Frame::new()
                    .fill(card_fill())
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0_f32, pop_stroke))
                    .show_or_glass(ui, crate::ui::surfaces::Elevation::Popover, |ui| {
                        ui.set_width(panel_w - 32.0);
                        ScrollArea::vertical()
                            .max_height(panel_max_h)
                            .show(ui, |ui| {
                                text_panel(ui, s, fb, meta, cur, acts);
                            });
                    });
            });
        let clicked_out = s.panel_open
            && ui.input(|i| i.pointer.any_pressed())
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !area.response.rect.contains(p) && !btn.rect.contains(p));
        if clicked_out || (s.panel_open && ui.input(|i| i.key_pressed(Key::Escape))) {
            s.panel_open = false;
        }
    }
    setup_dirty
}

pub(super) fn text_panel(
    ui: &mut Ui,
    s: &mut EditorSession,
    fb: &FontBook,
    meta: &FlowMeta,
    cur: CharStyle,
    acts: &mut Vec<Act>,
) {
    let _ = &s;
    crate::ui::widgets::bouncy_label(
        ui,
        "text_panel_title",
        "Text",
        19.0,
        text_primary(),
        crate::ui::theme::display_family(),
    );
    ui.columns(2, |cols| {
        {
            let ui = &mut cols[0];
            section(ui, "Font");
            ui.horizontal_wrapped(|ui| {
                let eff_font = if cur.font == 0 {
                    meta.default_font
                } else {
                    cur.font
                };
                {
                    let dd_id = ui.make_persistent_id("rt_font_dd");
                    let open = ui
                        .ctx()
                        .data(|d| d.get_temp::<bool>(dd_id))
                        .unwrap_or(false);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(152.0, 26.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let wb = document_accent();
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(4),
                        if open {
                            wb.gamma_multiply(0.12)
                        } else if resp.hovered() {
                            fill_soft()
                        } else {
                            fill_control()
                        },
                    );
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(4),
                        Stroke::new(
                            1.0_f32,
                            if open {
                                wb.gamma_multiply(0.75)
                            } else {
                                border_subtle()
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let clip = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 8.0, rect.top()),
                        egui::pos2((rect.right() - 20.0).max(rect.left() + 8.0), rect.bottom()),
                    );
                    ui.painter().with_clip_rect(clip).text(
                        egui::pos2(rect.left() + 8.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        FontBook::name_of(eff_font),
                        FontId::proportional(12.0),
                        text_primary(),
                    );
                    crate::ui::icons::paint_icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            egui::pos2(rect.right() - 10.0, rect.center().y),
                            Vec2::splat(10.0),
                        ),
                        if open {
                            crate::ui::icons::IconKind::ChevronUp
                        } else {
                            crate::ui::icons::IconKind::ChevronDown
                        },
                        text_secondary(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::ComboBox,
                            ui.is_enabled(),
                            FontBook::name_of(eff_font),
                        )
                    });
                    let clicked = resp.on_hover_text("Font family").clicked();
                    if clicked {
                        ui.ctx().data_mut(|d| d.insert_temp(dd_id, !open));
                    }
                    if open {
                        let mut picked = false;
                        let pop = egui::Area::new(dd_id.with("popover"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(rect.left_bottom() + Vec2::new(0.0, 4.0))
                            .constrain_to(ui.ctx().content_rect().shrink(8.0))
                            .show(ui.ctx(), |ui| {
                                crate::ui::surfaces::frame(
                                    ui,
                                    10,
                                    crate::ui::surfaces::Elevation::Popover,
                                    Margin::same(4),
                                    |ui| {
                                        ui.set_min_width(184.0);
                                        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                            for (id, name, _) in CATALOG {
                                                if fb.available(*id) || *id == 1 {
                                                    // Each family is drawn in its own typeface, so the list is its own preview.
                                                    let label = RichText::new(*name)
                                                        .size(15.0)
                                                        .family(fb.family(*id, 0));
                                                    if ui
                                                        .selectable_label(eff_font == *id, label)
                                                        .clicked()
                                                    {
                                                        acts.push(Act::Font(*id));
                                                        picked = true;
                                                    }
                                                }
                                            }
                                        });
                                    },
                                );
                            });
                        if picked
                            || ui.ctx().input(|i| i.key_pressed(Key::Escape))
                            || (pop.response.clicked_elsewhere() && !clicked)
                        {
                            ui.ctx().data_mut(|d| d.insert_temp(dd_id, false));
                        }
                    }
                }
                let mut eff_size = if cur.size_pt == 0 {
                    meta.default_size_pt
                } else {
                    cur.size_pt
                };
                const ALL_SIZE_ITEMS: [(u8, &str); 16] = [
                    (8, "8"),
                    (9, "9"),
                    (10, "10"),
                    (11, "11"),
                    (12, "12"),
                    (14, "14"),
                    (16, "16"),
                    (18, "18"),
                    (20, "20"),
                    (22, "22"),
                    (24, "24"),
                    (28, "28"),
                    (32, "32"),
                    (36, "36"),
                    (48, "48"),
                    (72, "72"),
                ];
                let mut sz_lbl = crate::ui::kit_widgets::StackStr::<8>::new();
                let _ = core::fmt::Write::write_fmt(&mut sz_lbl, format_args!("{eff_size}"));
                if word_ribbon_dropdown(
                    ui,
                    "rt_size",
                    sz_lbl.as_str(),
                    &mut eff_size,
                    &ALL_SIZE_ITEMS,
                    58.0,
                    "Font size",
                ) {
                    acts.push(Act::Size(eff_size));
                }
                if rbtn(ui, "A+", false, "Grow font").clicked() {
                    acts.push(Act::SizeDelta(1));
                }
                if rbtn(ui, "A-", false, "Shrink font").clicked() {
                    acts.push(Act::SizeDelta(-1));
                }
            });
            {
                // Live specimen in the selected family, weight, slant and size (capped for the panel).
                let eff_font = if cur.font == 0 {
                    meta.default_font
                } else {
                    cur.font
                };
                let eff_size = if cur.size_pt == 0 {
                    meta.default_size_pt
                } else {
                    cur.size_pt
                };
                let mut flags = 0u8;
                if cur.has(BOLD) {
                    flags |= BOLD;
                }
                if cur.has(ITALIC) {
                    flags |= ITALIC;
                }
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::hover());
                ui.painter().rect_filled(rect, 12, fill_soft());
                ui.painter().text(
                    egui::Pos2::new(rect.left() + 12.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "The quick brown fox 0123",
                    egui::FontId::new(
                        (eff_size as f32).clamp(10.0, 24.0),
                        fb.family(eff_font, flags),
                    ),
                    text_primary(),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if glyph_btn(ui, 0, cur.has(BOLD), "Bold").clicked() {
                    acts.push(Act::Toggle(BOLD));
                }
                if glyph_btn(ui, 1, cur.has(ITALIC), "Italic").clicked() {
                    acts.push(Act::Toggle(ITALIC));
                }
                if glyph_btn(ui, 2, cur.has(UNDERLINE), "Underline").clicked() {
                    acts.push(Act::Toggle(UNDERLINE));
                }
                if glyph_btn(ui, 3, cur.has(STRIKE), "Strikethrough").clicked() {
                    acts.push(Act::Toggle(STRIKE));
                }
                if glyph_btn(ui, 4, cur.has(SUB), "Subscript").clicked() {
                    acts.push(Act::Toggle(SUB));
                }
                if glyph_btn(ui, 5, cur.has(SUPER), "Superscript").clicked() {
                    acts.push(Act::Toggle(SUPER));
                }
                if ribbon_icon(
                    ui,
                    crate::ui::icons::IconKind::Eraser,
                    false,
                    "Clear all formatting",
                )
                .clicked()
                {
                    acts.push(Act::ClearFormat);
                }
            });

            section(ui, "TEXT COLOUR");
            let mut pick = None;
            swatches(ui, cur.color, "Auto", &mut pick);
            if let Some(c) = pick {
                acts.push(Act::Color(c));
            }
            section(ui, "HIGHLIGHT");
            let mut pick = None;
            swatches(ui, cur.bg, "None", &mut pick);
            if let Some(c) = pick {
                acts.push(Act::Highlight(c));
            }

            section(ui, "CHANGE CASE");
            ui.horizontal_wrapped(|ui| {
                for (name, m) in [
                    ("ABC", 0u8),
                    ("abc", 1),
                    ("Abc Def", 2),
                    ("Abc def", 3),
                    ("aBC", 4),
                ] {
                    if rbtn(ui, name, false, "Change case of the selection").clicked() {
                        acts.push(Act::ChangeCase(m));
                    }
                }
            });
        }
        {
            let ui = &mut cols[1];
            section(ui, "SPACING");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Letters").color(text_secondary()));
                let mut v = cur.spacing as f32 / 10.0;
                if ui
                    .add(
                        crate::ui::widgets::LiquidSlider::new(&mut v, -2.0..=10.0)
                            .suffix(" pt")
                            .fixed_decimals(1),
                    )
                    .changed()
                {
                    acts.push(Act::LetterSpacing((v * 10.0).round() as i8));
                }
            });
            ui.horizontal(|ui| {
                for (name, v) in [("Tight", -5i8), ("Normal", 0), ("Wide", 15), ("Extra", 30)] {
                    if rbtn(ui, name, cur.spacing == v, "Letter spacing preset").clicked() {
                        acts.push(Act::LetterSpacing(v));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Lines  ").color(text_secondary()));
                let mut ls = meta.line_spacing;
                if ui
                    .add(
                        crate::ui::widgets::LiquidSlider::new(&mut ls, 0.8..=3.0).fixed_decimals(2),
                    )
                    .changed()
                {
                    acts.push(Act::Spacing(ls));
                }
            });
            ui.horizontal(|ui| {
                for sp in [1.0f32, 1.15, 1.5, 2.0] {
                    if rbtn(
                        ui,
                        format!("{sp}"),
                        (meta.line_spacing - sp).abs() < 0.01,
                        "Line spacing",
                    )
                    .clicked()
                    {
                        acts.push(Act::Spacing(sp));
                    }
                }
            });

            section(ui, "PARAGRAPH");
            ui.horizontal(|ui| {
                for (i, (icon, tip)) in [
                    (crate::ui::icons::IconKind::AlignLeft, "Align left (Ctrl+L)"),
                    (crate::ui::icons::IconKind::AlignCenter, "Center (Ctrl+E)"),
                    (crate::ui::icons::IconKind::AlignRight, "Right (Ctrl+R)"),
                    (crate::ui::icons::IconKind::AlignJustify, "Justify"),
                ]
                .into_iter()
                .enumerate()
                {
                    if ribbon_icon(ui, icon, meta.align == i as u8, tip).clicked() {
                        acts.push(Act::Align(i as u8));
                    }
                }
            });
            ui.horizontal(|ui| {
                if ribbon_icon(ui, crate::ui::icons::IconKind::List, false, "Bulleted list")
                    .clicked()
                {
                    acts.push(Act::Bullet);
                }
                if ribbon_icon(
                    ui,
                    crate::ui::icons::IconKind::NumberList,
                    false,
                    "Numbered list",
                )
                .clicked()
                {
                    acts.push(Act::Number);
                }
                if ribbon_icon(
                    ui,
                    crate::ui::icons::IconKind::CheckList,
                    false,
                    "Checklist",
                )
                .clicked()
                {
                    acts.push(Act::Check);
                }
                if ribbon_icon(
                    ui,
                    crate::ui::icons::IconKind::IndentOut,
                    false,
                    "Decrease indent (Shift+Tab)",
                )
                .clicked()
                {
                    acts.push(Act::Outdent);
                }
                if ribbon_icon(
                    ui,
                    crate::ui::icons::IconKind::IndentIn,
                    false,
                    "Increase indent (Tab)",
                )
                .clicked()
                {
                    acts.push(Act::Indent);
                }
            });

            section(ui, "STYLES");
            ui.horizontal_wrapped(|ui| {
                // Each style is drawn as it will look: its weight, slant, colour and shading.
                for st in ParaStyle::ALL {
                    let sig = st.signature();
                    let size = if sig.size_pt == 0 {
                        12.5
                    } else {
                        (9.5 + sig.size_pt as f32 * 0.28).clamp(11.0, 18.0)
                    };
                    let mut t = RichText::new(st.label()).size(size);
                    if sig.color != 0 {
                        let mut col = rgb_c32(u32_rgb(sig.color));
                        if sig.bg == 0 && is_dark() {
                            let luma = 0.2126 * col.r() as f32
                                + 0.7152 * col.g() as f32
                                + 0.0722 * col.b() as f32;
                            if luma < 110.0 {
                                col = text_primary();
                            }
                        }
                        t = t.color(col);
                    }
                    if sig.has(BOLD) {
                        t = t.strong();
                    }
                    if sig.has(ITALIC) {
                        t = t.italics();
                    }
                    if sig.font == 1 {
                        t = t.monospace();
                    }
                    let mut b = egui::Button::new(t).corner_radius(CornerRadius::same(8));
                    if sig.bg != 0 {
                        b = b.fill(rgb_c32(u32_rgb(sig.bg)));
                    }
                    if ui.add(b).clicked() {
                        acts.push(Act::Preset(st));
                    }
                }
            });

            section(ui, "Page");
            ui.horizontal(|ui| {
                for (i, n) in ["White", "Cream", "Dark"].iter().enumerate() {
                    if rbtn(ui, *n, meta.paper == i as u8, "Page colour").clicked() {
                        acts.push(Act::Paper(i as u8));
                    }
                }
            });
        }
    });
}

pub(super) fn find_bar(ui: &mut Ui, s: &mut EditorSession, text: &str, acts: &mut Vec<Act>) {
    ui.add_space(6.0);
    Frame::new()
        .fill(word_ribbon_surface())
        .corner_radius(CornerRadius::same(8))
        .stroke(Stroke::new(
            1.0_f32,
            if is_dark() {
                Color32::from_white_alpha(22)
            } else {
                crate::ui::theme::HAIRLINE_LIGHT
            },
        ))
        .inner_margin(Margin::symmetric(12, 4))
        .show_or_glass(ui, crate::ui::surfaces::Elevation::Pill, |ui| {
            let (matches, find_err): (Arc<[(usize, usize)]>, Option<String>) =
                match s.find_cached(text) {
                    Ok(m) => (m, None),
                    Err(e) => (Arc::from([]), Some(e.to_owned())),
                };
            ui.horizontal(|ui| {
                ui.label("Find");
                let r = ui.add(crate::ui::theme::line_edit(&mut s.find).desired_width(180.0));
                if r.changed() {
                    s.match_idx = 0;
                }
                ui.label(
                    RichText::new(if let Some(e) = &find_err {
                        e.clone()
                    } else if s.find.is_empty() {
                        String::new()
                    } else if matches.is_empty() {
                        "No results".into()
                    } else {
                        format!(
                            "{} of {}",
                            s.match_idx.min(matches.len() - 1) + 1,
                            matches.len()
                        )
                    })
                    .color(text_secondary()),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (word_chip(ui, "Next", false).clicked() || enter) && !matches.is_empty() {
                    s.match_idx = (s.match_idx + 1) % matches.len();
                    s.jump = Some(matches[s.match_idx]);
                }
                if word_chip(ui, "Prev", false).clicked() && !matches.is_empty() {
                    s.match_idx = (s.match_idx + matches.len() - 1) % matches.len();
                    s.jump = Some(matches[s.match_idx]);
                }
                if word_chip(ui, "Aa", s.match_case)
                    .on_hover_text("Match case")
                    .clicked()
                {
                    s.match_case = !s.match_case;
                }
                if word_chip(ui, "ab", s.whole_word)
                    .on_hover_text("Whole words")
                    .clicked()
                {
                    s.whole_word = !s.whole_word;
                }
                if word_chip(ui, ".*", s.use_regex)
                    .on_hover_text("Regular expression")
                    .clicked()
                {
                    s.use_regex = !s.use_regex;
                }
                if s.replace_open {
                    ui.separator();
                    ui.label("Replace");
                    ui.add(crate::ui::theme::line_edit(&mut s.replace).desired_width(150.0));
                    if word_chip(ui, "Replace", false).clicked() && !matches.is_empty() {
                        acts.push(Act::Insert("\u{1}replace_one".into()));
                    }
                    if word_chip(ui, "Replace All", true).clicked() {
                        acts.push(Act::Insert("\u{1}replace_all".into()));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if crate::ui::icons::dark_icon_button(
                        ui,
                        crate::ui::icons::IconKind::Close,
                        false,
                        "Close",
                        32.0,
                    )
                    .clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        s.find_open = false;
                        s.replace_open = false;
                    }
                });
            });
        });
}
