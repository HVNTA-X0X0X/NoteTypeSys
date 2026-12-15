//! Word ribbon toolbar, formatting inspector panel, and Find & Replace bar.

use super::Act;
use super::PALETTE;
use super::SIZES;
use super::rgb_c32;
use super::session::EditorSession;
use super::session::FontBook;
use super::{CATALOG, ParaStyle};
use crate::engine::richtext::*;
use crate::ui::motion;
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
use egui::Shadow;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use egui::epaint::text::FontId;
use std::sync::Arc;

// ------------------------------------------------------------------------------------------
// Ribbon
// ------------------------------------------------------------------------------------------

/// Icon button for the ribbon (32 px, selectable).
pub(super) fn ribbon_icon(
    ui: &mut Ui,
    icon: crate::ui::icons::IconKind,
    selected: bool,
    tip: &str,
) -> egui::Response {
    crate::ui::icons::dark_icon_button(ui, icon, selected, tip, crate::ui::grid::CONTROL)
}

/// Typographic button: the letter is the icon (B bold, I italic, U underline, S strike, x2 / x-2).
pub(super) fn glyph_btn(ui: &mut Ui, kind: u8, selected: bool, tip: &str) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::splat(crate::ui::grid::CONTROL), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 8, toolbar_active_pill());
    } else if resp.hovered() {
        p.rect_filled(rect, 8, toolbar_hover());
    }
    let col = if selected { accent_color() } else { icon_fg() };
    let c = rect.center();
    let big = FontId::new(17.0, crate::ui::theme::semibold_family());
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
                    font_id: FontId::new(17.0, egui::FontFamily::Proportional),
                    color: col,
                    italics: true,
                    ..Default::default()
                },
            );
            let g = ui.fonts(|f| f.layout_job(job));
            p.galley(c - g.size() * 0.5, g, col);
        }
        2 => {
            p.text(
                c - Vec2::new(0.0, 1.0),
                egui::Align2::CENTER_CENTER,
                "U",
                FontId::new(16.0, egui::FontFamily::Proportional),
                col,
            );
            p.hline(c.x - 5.0..=c.x + 5.0, c.y + 9.0, Stroke::new(1.5_f32, col));
        }
        3 => {
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "S",
                FontId::new(16.0, egui::FontFamily::Proportional),
                col,
            );
            p.hline(c.x - 6.0..=c.x + 6.0, c.y, Stroke::new(1.5_f32, col));
        }
        4 => {
            p.text(
                c - Vec2::new(3.0, 1.0),
                egui::Align2::CENTER_CENTER,
                "x",
                FontId::new(16.0, egui::FontFamily::Proportional),
                col,
            );
            p.text(
                c + Vec2::new(6.0, 5.0),
                egui::Align2::CENTER_CENTER,
                "2",
                FontId::new(9.0, egui::FontFamily::Proportional),
                col,
            );
        }
        _ => {
            p.text(
                c - Vec2::new(3.0, -1.0),
                egui::Align2::CENTER_CENTER,
                "x",
                FontId::new(16.0, egui::FontFamily::Proportional),
                col,
            );
            p.text(
                c + Vec2::new(6.0, -6.0),
                egui::Align2::CENTER_CENTER,
                "2",
                FontId::new(9.0, egui::FontFamily::Proportional),
                col,
            );
        }
    }
    resp.on_hover_text(tip)
}

/// A uniform 28 px dropdown pill (icon, label, chevron) matching Save/Editing/Comments chrome.
pub(super) fn menu_pill(
    ui: &mut Ui,
    id: &str,
    icon: crate::ui::icons::IconKind,
    label: &str,
    add: impl FnOnce(&mut Ui),
) {
    let pid = ui.make_persistent_id(id);
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_primary());
    let w = (galley.size().x + 44.0).max(76.0);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if r.is_pointer_button_down_on() || r.hovered() {
            fill_soft()
        } else {
            fill_control()
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            fill,
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
        crate::ui::icons::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 14.0, rect.center().y),
                Vec2::splat(13.0),
            ),
            icon,
            text_primary(),
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 25.0, rect.center().y - galley.size().y * 0.5),
            galley,
            text_primary(),
        );
        crate::ui::icons::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(
                egui::pos2(rect.right() - 12.0, rect.center().y),
                Vec2::splat(11.0),
            ),
            crate::ui::icons::IconKind::ChevronDown,
            text_secondary(),
        );
    }
    if r.clicked() {
        ui.memory_mut(|m| m.toggle_popup(pid));
    }
    egui::popup_below_widget(ui, pid, &r, egui::PopupCloseBehavior::CloseOnClick, |ui| {
        ui.set_min_width(230.0);
        add(ui);
    });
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

/// Word-familiar NoteTypeSys 9-tab ribbon with per-document IDs, Alt+1..=9 navigation, named Home
/// groups, width-aware quick actions, and a viewport-constrained formatting popover.
#[allow(clippy::too_many_arguments)]
pub(super) fn word_big_btn(
    ui: &mut Ui,
    icon: crate::ui::icons::IconKind,
    label: &str,
    selected: bool,
    tip: &str,
) -> egui::Response {
    let fg = if selected {
        accent_color()
    } else {
        text_primary()
    };
    let bg = if selected {
        accent_color().gamma_multiply(0.14)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, accent_color().gamma_multiply(0.45))
    } else {
        Stroke::NONE
    };
    let w = (label.len() as f32 * 5.8 + 16.0).clamp(44.0, 74.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 44.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hov = crate::ui::motion::hover_fade(ui.ctx(), resp.id.with("wb_hov"), resp.hovered());
        let hover_bg = if selected {
            bg
        } else if hov > 0.01 {
            fill_soft().gamma_multiply(hov)
        } else {
            bg
        };
        let draw_rect = rect.translate(Vec2::new(0.0, -hov));
        ui.painter().rect(
            draw_rect,
            CornerRadius::same(8),
            hover_bg,
            stroke,
            egui::StrokeKind::Inside,
        );
        let icon_pos = egui::pos2(draw_rect.center().x, draw_rect.top() + 15.0);
        crate::ui::icons::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(icon_pos, Vec2::splat(15.0)),
            icon,
            fg,
        );
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(10.5),
            if selected { fg } else { text_secondary() },
        );
        let text_pos = egui::pos2(
            draw_rect.center().x - galley.size().x * 0.5,
            draw_rect.bottom() - galley.size().y - 3.0,
        );
        ui.painter().galley(text_pos, galley, text_secondary());
    }
    crate::ui::kit_widgets::track_tooltip(&resp, tip);
    resp.on_hover_text(tip)
}

pub(super) fn word_small_btn(
    ui: &mut Ui,
    icon: Option<crate::ui::icons::IconKind>,
    label: &str,
    selected: bool,
    tip: &str,
) -> egui::Response {
    let fg = if selected {
        accent_color()
    } else {
        text_primary()
    };
    let bg = if selected {
        accent_color().gamma_multiply(0.14)
    } else {
        fill_soft()
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, accent_color().gamma_multiply(0.45))
    } else {
        Stroke::new(1.0_f32, border_subtle())
    };
    let w =
        (label.len() as f32 * 6.4 + if icon.is_some() { 30.0 } else { 16.0 }).clamp(34.0, 148.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() && !selected {
            fill_control()
        } else {
            bg
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let mut x = rect.left() + 8.0;
        if let Some(ic) = icon {
            crate::ui::icons::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(x + 6.0, rect.center().y),
                    Vec2::splat(12.5),
                ),
                ic,
                fg,
            );
            x += 16.0;
        }
        let galley =
            ui.painter()
                .layout_no_wrap(label.to_owned(), egui::FontId::proportional(11.5), fg);
        let text_x = if icon.is_some() {
            x
        } else {
            rect.center().x - galley.size().x * 0.5
        };
        ui.painter().galley(
            egui::pos2(text_x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    crate::ui::kit_widgets::track_tooltip(&resp, tip);
    resp.on_hover_text(tip)
}

pub(super) fn word_ribbon_group(ui: &mut Ui, title: &str, add_body: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            let body_resp = ui
                .allocate_ui_with_layout(
                    Vec2::new(0.0, 52.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                        add_body(ui);
                    },
                )
                .response;
            let title_galley = ui.painter().layout_no_wrap(
                title.to_owned(),
                egui::FontId::proportional(10.0),
                text_muted(),
            );
            let lbl_w = body_resp.rect.width().max(title_galley.size().x + 8.0);
            let (lbl_rect, _) =
                ui.allocate_exact_size(Vec2::new(lbl_w, 14.0), egui::Sense::hover());
            let pos = egui::pos2(
                lbl_rect.center().x - title_galley.size().x * 0.5,
                lbl_rect.center().y - title_galley.size().y * 0.5,
            );
            ui.painter().galley(pos, title_galley, text_muted());
        });
        let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(6.0, 62.0), egui::Sense::hover());
        let x = sep_rect.center().x;
        ui.painter().line_segment(
            [
                egui::pos2(x, sep_rect.top() + 4.0),
                egui::pos2(x, sep_rect.bottom() - 4.0),
            ],
            Stroke::new(1.0_f32, border_subtle()),
        );
    });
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
    use crate::engine::wordcraft::{
        CitationStyle, DocStyleSet, DocViewMode, EditingMode, MarkupMode, QUICK_SYMBOLS,
        WordDrawer, format_bibliography,
    };

    let mut setup_dirty = false;
    let mut text_btn: Option<egui::Response> = None;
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

    Frame::new()
        .fill(card_fill())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 8))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .shadow(Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(18) })
        .show(ui, |ui| {
            // MS Word 2026 Quick Access + Document Title + Tell-Me Search + Mode/Share Strip
            ui.horizontal(|ui| {
                ui.set_height(28.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                if ribbon_icon(ui, crate::ui::icons::IconKind::Check, false, "Save document (Ctrl+S)").clicked() {
                    acts.push(Act::Save);
                }
                if ribbon_icon(ui, crate::ui::icons::IconKind::Undo, false, "Undo (Ctrl+Z)").clicked() {
                    acts.push(Act::Undo);
                }
                if ribbon_icon(ui, crate::ui::icons::IconKind::Redo, false, "Redo (Ctrl+Y)").clicked() {
                    acts.push(Act::Redo);
                }
                if !narrow {
                    let left_budget = (avail_w - 490.0).max(160.0);
                    ui.allocate_ui(Vec2::new(left_budget, 28.0), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let doc_title = if doc_title.trim().is_empty() { "Untitled Document" } else { doc_title.trim() };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(doc_title)
                                        .size(12.5)
                                        .family(crate::ui::theme::semibold_family())
                                        .color(text_primary()),
                                )
                                .truncate(),
                            );
                            if left_budget >= 320.0
                                && crate::ui::nsm::search_trigger(ui, ("word_tell_me", doc_id), "Tell me what you want to do…", "Ctrl+K").clicked()
                            {
                                crate::ui::command_palette::toggle(ui.ctx());
                            }
                        });
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if crate::ui::nsm::button(
                        ui,
                        ("rb_save", doc_id),
                        None,
                        "Save",
                        crate::ui::nsm::ButtonVariant::Primary,
                        26.0,
                    )
                    .on_hover_text("Save document (Ctrl+S)")
                    .clicked()
                    {
                        acts.push(Act::Save);
                    }
                    menu_pill(ui, &format!("rb_export_{doc_id}"), crate::ui::icons::IconKind::Export, "Export", |ui| {
                        use crate::ui::icons::{IconKind as I, menu_row};
                        if menu_row(ui, I::Export, "Word document (.docx)").clicked() { acts.push(Act::Export("docx")); }
                        if menu_row(ui, I::Print, "Vector PDF (.pdf)").clicked() { acts.push(Act::Export("pdf")); }
                        if menu_row(ui, I::Page, "OpenDocument (.odt)").clicked() { acts.push(Act::Export("odt")); }
                        if menu_row(ui, I::Bookmark, "EPUB eBook (.epub)").clicked() { acts.push(Act::Export("epub")); }
                        if menu_row(ui, I::Page, "WordML 2003 (.xml)").clicked() { acts.push(Act::Export("wordml")); }
                        if menu_row(ui, I::TextBox, "Markdown (.md)").clicked() { acts.push(Act::Export("md")); }
                        if menu_row(ui, I::Present, "Web page (.html)").clicked() { acts.push(Act::Export("html")); }
                        if menu_row(ui, I::Folder, "Rich text (.rtf)").clicked() { acts.push(Act::Export("rtf")); }
                        if menu_row(ui, I::List, "Plain text (.txt)").clicked() { acts.push(Act::Export("txt")); }
                    });
                    let mode_lbl = s.wc.editing_mode.label();
                    if crate::ui::widgets::tool_chip(ui, mode_lbl, s.wc.editing_mode != EditingMode::Editing)
                        .on_hover_text("Cycle Editing / Reviewing / Viewing mode")
                        .clicked()
                    {
                        s.wc.editing_mode = match s.wc.editing_mode {
                            EditingMode::Editing => {
                                wd.track_changes = true;
                                wd.read_only = false;
                                setup_dirty = true;
                                EditingMode::Reviewing
                            }
                            EditingMode::Reviewing => {
                                wd.read_only = true;
                                setup_dirty = true;
                                EditingMode::Viewing
                            }
                            EditingMode::Viewing => {
                                wd.read_only = false;
                                setup_dirty = true;
                                EditingMode::Editing
                            }
                        };
                    }
                    let c_lbl = if wd.comments.is_empty() {
                        "Comments".to_owned()
                    } else {
                        format!("Comments ({})", wd.comments.len())
                    };
                    if crate::ui::widgets::tool_chip(ui, &c_lbl, s.wc.drawer == WordDrawer::Comments).clicked() {
                        s.wc.drawer = if s.wc.drawer == WordDrawer::Comments { WordDrawer::None } else { WordDrawer::Comments };
                    }
                    if ribbon_icon(
                        ui,
                        if s.ribbon_collapsed {
                            crate::ui::icons::IconKind::ChevronDown
                        } else {
                            crate::ui::icons::IconKind::ChevronUp
                        },
                        s.ribbon_collapsed,
                        if s.ribbon_collapsed { "Expand Ribbon" } else { "Collapse Ribbon" },
                    )
                    .clicked()
                    {
                        s.ribbon_collapsed = !s.ribbon_collapsed;
                    }
                });
            });
            ui.add_space(4.0);
            // MS Word 2026 Fluent flat tab strip with crisp 2.5px bottom accent underline
            egui::ScrollArea::horizontal()
                .id_salt(("notesys_text_ribbon_scroll", doc_id))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (idx, lbl) in tab_labels.iter().enumerate() {
                            let active = s.ribbon_tab == idx;
                            let font = FontId::new(12.0, if active { crate::ui::theme::semibold_family() } else { egui::FontFamily::Proportional });
                            let col = if active { text_primary() } else { text_secondary() };
                            let galley = ui.painter().layout_no_wrap((*lbl).to_owned(), font, col);
                            let w = galley.size().x + 18.0;
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
                            if resp.hovered() && !active {
                                ui.painter().rect_filled(r, CornerRadius::same(4), fill_soft());
                            }
                            ui.painter().galley(
                                egui::pos2(r.center().x - galley.size().x * 0.5, r.center().y - galley.size().y * 0.5 - 1.0),
                                galley,
                                col,
                            );
                            if active {
                                ui.painter().hline(
                                    (r.left() + 8.0)..=(r.right() - 8.0),
                                    r.bottom() - 1.5,
                                    Stroke::new(2.5_f32, accent_color()),
                                );
                            }
                            if resp.clicked() {
                                s.ribbon_tab = idx;
                            }
                        }
                    });
                });

            // Spring slide + collapse animation for MS Word 2026 Fluent ribbon body
            let anim_id = egui::Id::new(("word_ribbon_anim", doc_id));
            let (mut prev_tab, mut slide_spring, mut collapse_spring) = ui.ctx().data(|d| {
                d.get_temp::<(usize, crate::ui::kit_widgets::Spring1D, crate::ui::kit_widgets::Spring1D)>(anim_id)
            }).unwrap_or_else(|| (
                s.ribbon_tab,
                crate::ui::kit_widgets::Spring1D::new(0.0, 340.0, 28.0),
                crate::ui::kit_widgets::Spring1D::new(if s.ribbon_collapsed { 0.0 } else { 1.0 }, 320.0, 28.0),
            ));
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
            ui.ctx().data_mut(|d| d.insert_temp(anim_id, (prev_tab, slide_spring, collapse_spring)));

            let open_t = collapse_spring.value.clamp(0.0, 1.0);
            if open_t > 0.02 {
            ui.add_space(4.0 * open_t);
            let body_h = 72.0 * open_t;
            let fade_alpha = (1.0 - (slide_spring.value.abs() / 30.0)).clamp(0.35, 1.0) * open_t;
            egui::ScrollArea::horizontal()
                .id_salt(("notesys_ribbon_body_scroll", doc_id, s.ribbon_tab))
                .max_height(body_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
            ui.set_opacity(fade_alpha);
            if slide_spring.value.abs() > 0.25 {
                ui.add_space(slide_spring.value.max(0.0));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                let _close_ribbon_check = true;
                match s.ribbon_tab {
                    0 => {
                        word_ribbon_group(ui, "Document", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Check, "Save", false, "Save native NoteTypeSys document (Ctrl+S)").clicked() { acts.push(Act::Save); }
                            if word_big_btn(ui, crate::ui::icons::IconKind::Print, "Print", false, "Print document via system printer (Ctrl+P)").clicked() { acts.push(Act::PrintDoc); }
                            if word_big_btn(ui, crate::ui::icons::IconKind::Page, "Page Setup", false, "Configure page size, margins, headers & footers").clicked() {
                                acts.push(Act::Insert("\u{1}pagesetup".into()));
                            }
                            if word_big_btn(ui, crate::ui::icons::IconKind::ReadOnly, if wd.read_only { "Protected" } else { "Protect" }, wd.read_only, "Toggle read-only document protection").clicked() {
                                wd.read_only = !wd.read_only;
                                s.wc.editing_mode = if wd.read_only { EditingMode::Viewing } else { EditingMode::Editing };
                                setup_dirty = true;
                            }
                        });
                        word_ribbon_group(ui, "Export", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Export), "Word (.docx)", false, "Export Microsoft Word (.docx)").clicked() { acts.push(Act::Export("docx")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Print), "PDF (.pdf)", false, "Export multi-page Vector PDF").clicked() { acts.push(Act::Export("pdf")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Page), "ODT (.odt)", false, "Export ODF 1.2 OpenDocument Text").clicked() { acts.push(Act::Export("odt")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Bookmark), "EPUB (.epub)", false, "Export EPUB 3.0 eBook").clicked() { acts.push(Act::Export("epub")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Page), "WordML", false, "Export WordML 2003 XML").clicked() { acts.push(Act::Export("wordml")); }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::TextBox), "Markdown (.md)", false, "Export Markdown (.md)").clicked() { acts.push(Act::Export("md")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Present), "HTML (.html)", false, "Export Web Page (.html)").clicked() { acts.push(Act::Export("html")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Folder), "RTF (.rtf)", false, "Export Rich Text (.rtf)").clicked() { acts.push(Act::Export("rtf")); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::List), "Plain Text (.txt)", false, "Export Plain Text (.txt)").clicked() { acts.push(Act::Export("txt")); }
                                });
                            });
                        });
                    }
                    1 => {
                        word_ribbon_group(ui, "Clipboard", |ui| {
                            let fp_armed = s.wc.format_painter.is_some();
                            if word_big_btn(ui, crate::ui::icons::IconKind::Paste, "Paste", false, "Paste plain text (Ctrl+Shift+V)").clicked() {
                                acts.push(Act::PastePlain);
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Cut), "Cut", false, "Cut (Ctrl+X)").clicked() {
                                        acts.push(Act::Cut);
                                    }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Copy), "Copy", false, "Copy (Ctrl+C)").clicked() {
                                        acts.push(Act::Copy);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Highlighter), "Painter", fp_armed, "Format Painter").clicked() {
                                        acts.push(Act::FormatPainter);
                                    }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Eraser), "Clear", false, "Clear All Formatting").clicked() {
                                        acts.push(Act::ClearFormat);
                                    }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Font", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    let label = RichText::new("Aa  Font & Style").size(11.5).strong().color(if s.panel_open { Color32::WHITE } else { text_primary() });
                                    let r = ui.add(egui::Button::new(label).fill(if s.panel_open { accent_color() } else { fill_control() }).corner_radius(CornerRadius::same(4)).min_size(Vec2::new(104.0, 24.0)));
                                    if r.clicked() { s.panel_open = !s.panel_open; }
                                    text_btn = Some(r);
                                    let eff_font = if cur.font == 0 { meta.default_font } else { cur.font };
                                    egui::ComboBox::from_id_salt(("rb_home_font", doc_id))
                                        .width(104.0)
                                        .selected_text(FontBook::name_of(eff_font))
                                        .show_ui(ui, |ui| {
                                            for (id, name, _) in CATALOG {
                                                if (fb.available(*id) || *id == 1)
                                                    && ui.selectable_label(eff_font == *id, *name).clicked()
                                                {
                                                    acts.push(Act::Font(*id));
                                                }
                                            }
                                        });
                                    let eff_size = if cur.size_pt == 0 { meta.default_size_pt } else { cur.size_pt };
                                    egui::ComboBox::from_id_salt(("rb_home_fsize", doc_id))
                                        .width(52.0)
                                        .selected_text(format!("{eff_size}"))
                                        .show_ui(ui, |ui| {
                                            for sz in [8u8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72] {
                                                if ui.selectable_label(eff_size == sz, format!("{sz} pt")).clicked() {
                                                    acts.push(Act::Size(sz));
                                                }
                                            }
                                        });
                                    if word_small_btn(ui, None, "A-", false, "Shrink font").clicked() { acts.push(Act::SizeDelta(-1)); }
                                    if word_small_btn(ui, None, "A+", false, "Grow font").clicked() { acts.push(Act::SizeDelta(1)); }
                                });
                                ui.horizontal(|ui| {
                                    if glyph_btn(ui, 0, cur.has(BOLD), "Bold (Ctrl+B)").clicked() { acts.push(Act::Toggle(BOLD)); }
                                    if glyph_btn(ui, 1, cur.has(ITALIC), "Italic (Ctrl+I)").clicked() { acts.push(Act::Toggle(ITALIC)); }
                                    if glyph_btn(ui, 2, cur.has(UNDERLINE), "Underline (Ctrl+U)").clicked() { acts.push(Act::Toggle(UNDERLINE)); }
                                    if glyph_btn(ui, 3, cur.has(STRIKE), "Strikethrough").clicked() { acts.push(Act::Toggle(STRIKE)); }
                                    if glyph_btn(ui, 4, cur.has(SUB), "Subscript").clicked() { acts.push(Act::Toggle(SUB)); }
                                    if glyph_btn(ui, 5, cur.has(SUPER), "Superscript").clicked() { acts.push(Act::Toggle(SUPER)); }
                                    // MS Word Font Color ("A" + color bar) with GPU color_picker popover
                                    let fg_col = if cur.color != 0 {
                                        rgb_c32(u32_rgb(cur.color))
                                    } else {
                                        text_primary()
                                    };
                                    let fg_pid = ui.make_persistent_id(("rb_font_color_pop", doc_id));
                                    let (fg_r, fg_resp) = ui.allocate_exact_size(Vec2::new(28.0, 24.0), Sense::click());
                                    ui.painter().rect_filled(fg_r, CornerRadius::same(4), if fg_resp.hovered() { fill_control() } else { fill_soft() });
                                    ui.painter().rect_stroke(fg_r, CornerRadius::same(4), Stroke::new(1.0_f32, border_subtle()), egui::StrokeKind::Inside);
                                    ui.painter().text(egui::pos2(fg_r.center().x, fg_r.center().y - 2.0), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(12.5), text_primary());
                                    ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(fg_r.left() + 5.0, fg_r.bottom() - 5.0), Vec2::new(fg_r.width() - 10.0, 2.5)), 1.0, fg_col);
                                    let fg_resp = fg_resp.on_hover_text("Font color");
                                    if fg_resp.clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(fg_pid));
                                    }
                                    egui::popup_below_widget(ui, fg_pid, &fg_resp, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                                        let [r, g, b] = if cur.color != 0 { u32_rgb(cur.color) } else { [24, 24, 28] };
                                        let mut hsva = crate::ui::kit_widgets::Hsva::from_rgb(r, g, b, 255);
                                        if crate::ui::kit_widgets::color_picker(ui, &mut hsva) {
                                            let c = hsva.to_color32();
                                            acts.push(Act::Color(rgb_u32([c.r(), c.g(), c.b()])));
                                        }
                                        if ui.small_button("Automatic").clicked() {
                                            acts.push(Act::Color(0));
                                        }
                                    });
                                    // MS Word Text Highlight Color with GPU color_picker popover
                                    let hl_col = if cur.bg != 0 {
                                        rgb_c32(u32_rgb(cur.bg))
                                    } else {
                                        Color32::YELLOW
                                    };
                                    let hl_pid = ui.make_persistent_id(("rb_hl_color_pop", doc_id));
                                    let (hl_r, hl_resp) = ui.allocate_exact_size(Vec2::new(28.0, 24.0), Sense::click());
                                    ui.painter().rect_filled(hl_r, CornerRadius::same(4), if hl_resp.hovered() { fill_control() } else { fill_soft() });
                                    ui.painter().rect_stroke(hl_r, CornerRadius::same(4), Stroke::new(1.0_f32, border_subtle()), egui::StrokeKind::Inside);
                                    ui.painter().text(egui::pos2(hl_r.center().x, hl_r.center().y - 2.0), egui::Align2::CENTER_CENTER, "ab", egui::FontId::proportional(11.0), text_primary());
                                    ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(hl_r.left() + 5.0, hl_r.bottom() - 5.0), Vec2::new(hl_r.width() - 10.0, 2.5)), 1.0, hl_col);
                                    let hl_resp = hl_resp.on_hover_text("Text highlight color");
                                    if hl_resp.clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(hl_pid));
                                    }
                                    egui::popup_below_widget(ui, hl_pid, &hl_resp, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                                        let [r, g, b] = if cur.bg != 0 { u32_rgb(cur.bg) } else { [255, 235, 59] };
                                        let mut hsva = crate::ui::kit_widgets::Hsva::from_rgb(r, g, b, 255);
                                        if crate::ui::kit_widgets::color_picker(ui, &mut hsva) {
                                            let c = hsva.to_color32();
                                            acts.push(Act::Highlight(rgb_u32([c.r(), c.g(), c.b()])));
                                        }
                                        if ui.small_button("No Color").clicked() {
                                            acts.push(Act::Highlight(0));
                                        }
                                    });
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::Eraser, false, "Clear formatting").clicked() { acts.push(Act::ClearFormat); }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Paragraph", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::List, false, "Bulleted list").clicked() { acts.push(Act::Bullet); }
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::NumberList, false, "Numbered list").clicked() { acts.push(Act::Number); }
                                    egui::ComboBox::from_id_salt(("rb_list_scheme", doc_id))
                                        .width(64.0)
                                        .selected_text(s.wc.list_scheme.label())
                                        .show_ui(ui, |ui| {
                                            for sc in crate::engine::wordcraft::ListScheme::ALL {
                                                ui.selectable_value(&mut s.wc.list_scheme, sc, sc.label());
                                            }
                                        });
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::CheckList, false, "Checklist").clicked() { acts.push(Act::Check); }
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::IndentOut, false, "Decrease indent").clicked() { acts.push(Act::Outdent); }
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::IndentIn, false, "Increase indent").clicked() { acts.push(Act::Indent); }
                                    if word_small_btn(ui, None, "A→Z", false, "Sort selected lines alphabetically").clicked() { acts.push(Act::SortAlpha(true)); }
                                    if word_small_btn(ui, None, "¶", s.wc.show_invisibles, "Show/Hide formatting marks").clicked() { s.wc.show_invisibles = !s.wc.show_invisibles; }
                                });
                                ui.horizontal(|ui| {
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::AlignLeft, meta.align == 0, "Align left (Ctrl+L)").clicked() { acts.push(Act::Align(0)); }
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::AlignCenter, meta.align == 1, "Center (Ctrl+E)").clicked() { acts.push(Act::Align(1)); }
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::AlignRight, meta.align == 2, "Align right (Ctrl+R)").clicked() { acts.push(Act::Align(2)); }
                                    if ribbon_icon(ui, crate::ui::icons::IconKind::AlignJustify, meta.align == 3, "Justify").clicked() { acts.push(Act::Align(3)); }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Styles", |ui| {
                            let (th_hdr, _) = wd.theme.colors();
                            let th_hdr_col = rgb_c32([th_hdr[0], th_hdr[1], th_hdr[2]]);
                            Frame::new()
                                .fill(fill_control())
                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                                        for (lbl, p, sz, is_bold, use_theme) in [
                                            ("Normal", ParaStyle::Normal, 11.5_f32, false, false),
                                            ("Heading 1", ParaStyle::Heading(1), 13.5, true, true),
                                            ("Heading 2", ParaStyle::Heading(2), 12.5, true, true),
                                            ("Heading 3", ParaStyle::Heading(3), 12.0, true, false),
                                            ("Title", ParaStyle::Title, 14.0, true, true),
                                            ("Quote", ParaStyle::Quote, 11.5, false, false),
                                            ("Code", ParaStyle::Code, 11.0, false, false),
                                        ] {
                                            let (card_r, card_resp) = ui.allocate_exact_size(Vec2::new(56.0, 42.0), Sense::click());
                                            let hov = crate::ui::motion::hover_fade(ui.ctx(), card_resp.id.with("st_hov"), card_resp.hovered());
                                            let bg = if hov > 0.01 { fill_soft().gamma_multiply(0.85 + 0.15 * hov) } else { fill_soft() };
                                            ui.painter().rect(
                                                card_r,
                                                CornerRadius::same(4),
                                                bg,
                                                Stroke::new(1.0_f32, if hov > 0.1 { accent_color().gamma_multiply(hov * 0.7) } else { border_subtle() }),
                                                egui::StrokeKind::Inside,
                                            );
                                            let mut sample_font = if matches!(p, ParaStyle::Code) {
                                                egui::FontId::new(sz * 0.85, mono_family())
                                            } else {
                                                egui::FontId::new(sz * 0.95, if is_bold { crate::ui::theme::semibold_family() } else { egui::FontFamily::Proportional })
                                            };
                                            let sample_col = if use_theme {
                                                if is_dark() { accent_color() } else { th_hdr_col }
                                            } else if matches!(p, ParaStyle::Quote) {
                                                text_secondary()
                                            } else {
                                                text_primary()
                                            };
                                            let _ = &mut sample_font;
                                            ui.painter().text(
                                                egui::pos2(card_r.center().x, card_r.top() + 14.0),
                                                egui::Align2::CENTER_CENTER,
                                                "AaBbCc",
                                                sample_font,
                                                sample_col,
                                            );
                                            ui.painter().text(
                                                egui::pos2(card_r.center().x, card_r.bottom() - 8.0),
                                                egui::Align2::CENTER_CENTER,
                                                lbl,
                                                egui::FontId::proportional(9.5),
                                                text_secondary(),
                                            );
                                            crate::ui::kit_widgets::track_tooltip(&card_resp, lbl);
                                            if card_resp.on_hover_text(format!("Apply {lbl} style")).clicked() {
                                                acts.push(Act::Preset(p));
                                            }
                                        }
                                    });
                                });
                        });
                        word_ribbon_group(ui, "Editing", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Search, "Find", s.find_open && !s.replace_open, "Find (Ctrl+F)").clicked() { acts.push(Act::Find); }
                            if word_big_btn(ui, crate::ui::icons::IconKind::Swap, "Replace", s.replace_open, "Replace (Ctrl+H)").clicked() { acts.push(Act::Replace); }
                        });
                        word_ribbon_group(ui, "Voice", |ui| {
                            if word_big_btn(
                                ui,
                                if stt_active { crate::ui::icons::IconKind::Stop } else { crate::ui::icons::IconKind::Mic },
                                if stt_active { "Stop" } else { "Dictate" },
                                stt_active,
                                if stt_active { "Stop Dictation (Esc)" } else { "Dictate (Ctrl+Shift+M)" },
                            ).clicked() {
                                acts.push(Act::Dictate);
                            }
                            let mut ac = crate::engine::autocorrect::global_options();
                            if word_big_btn(ui, crate::ui::icons::IconKind::Sparkles, "Editor", ac.enabled, "Toggle local Autocorrect & Proofing").clicked() {
                                ac.enabled = !ac.enabled;
                                crate::engine::autocorrect::set_global_options(ac);
                            }
                        });
                    }
                    2 => {
                        word_ribbon_group(ui, "Pages", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Page, "Cover Page", false, "Insert structured Cover Page").clicked() {
                                acts.push(Act::Insert(format!("# Document Title\nSubtitle\n\nAuthor · {}\n\n────────────────────────────────────────\n\n", chrono::Local::now().format("%B %-d, %Y"))));
                            }
                            if word_big_btn(ui, crate::ui::icons::IconKind::AddPage, "Page Break", false, "Insert manual page break (Ctrl+Enter)").clicked() {
                                s.wc.push_block_undo(&wd.blocks);
                                let id = wd.alloc_id();
                                s.wc.active_block_idx = wd.insert_block_after(
                                    s.wc.active_block_idx,
                                    crate::engine::wordcraft::DocBlock::PageBreak { id },
                                );
                                setup_dirty = true;
                            }
                        });
                        word_ribbon_group(ui, "Tables & Media", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::DatabaseGrid), "Table 3×3", false, "Insert editable formula table").clicked() { acts.push(Act::InsertGridTable(3, 3)); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Grid), "Table 5×4", false, "Insert 5×4 formula table").clicked() { acts.push(Act::InsertGridTable(5, 4)); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Image), "Picture…", false, "Embed PNG/JPEG image with wrap & caption").clicked() { acts.push(Act::InsertImage); }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Radial), "Chart", false, "Insert interactive Bar / Line / Pie chart").clicked() { acts.push(Act::InsertChart); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::GraphNetwork), "SmartArt", false, "Insert Process / Cycle / Hierarchy / Matrix diagram").clicked() { acts.push(Act::InsertSmartArt); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Sparkles), "WordArt", false, "Insert styled WordArt display text").clicked() { acts.push(Act::InsertWordArt); }
                                    menu_pill(ui, &format!("rb_fc_{doc_id}"), crate::ui::icons::IconKind::CheckList, "Form", |ui| {
                                        if crate::ui::widgets::tool_chip(ui, "Checkbox", false).clicked() { acts.push(Act::InsertFormControl(0)); ui.close_menu(); }
                                        if crate::ui::widgets::tool_chip(ui, "Dropdown", false).clicked() { acts.push(Act::InsertFormControl(1)); ui.close_menu(); }
                                        if crate::ui::widgets::tool_chip(ui, "Date Picker", false).clicked() { acts.push(Act::InsertFormControl(2)); ui.close_menu(); }
                                        if crate::ui::widgets::tool_chip(ui, "Text Field", false).clicked() { acts.push(Act::InsertFormControl(3)); ui.close_menu(); }
                                    });
                                });
                            });
                        });
                        word_ribbon_group(ui, "Links", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Connector, "Link", false, "Insert hyperlink template").clicked() { acts.push(Act::Insert("[Link text](https://)".into())); }
                            if word_big_btn(ui, crate::ui::icons::IconKind::Bookmark, "Bookmark", false, "Insert bookmark anchor").clicked() { acts.push(Act::Insert("[#section-anchor]".into())); }
                            if word_big_btn(ui, crate::ui::icons::IconKind::StickyNote, "Comment", s.wc.drawer == WordDrawer::Comments, "Add comment in right pane").clicked() {
                                s.wc.drawer = WordDrawer::Comments;
                            }
                        });
                        word_ribbon_group(ui, "Header & Footer", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::SplitView, "Header/Footer", s.wc.hf_editor_open, "Edit document header & footer").clicked() {
                                s.wc.hf_editor_open = !s.wc.hf_editor_open;
                            }
                            if word_big_btn(ui, crate::ui::icons::IconKind::NumberList, "Page #", setup.footer.contains("{page}"), "Add page numbers to footer").clicked()
                                && !setup.footer.contains("{page}")
                            {
                                if !setup.footer.is_empty() { setup.footer.push_str("  ·  "); }
                                setup.footer.push_str("Page {page} of {pages}");
                                setup_dirty = true;
                            }
                        });
                        word_ribbon_group(ui, "Text & Symbols", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::TextBox), "Callout", false, "Insert callout block").clicked() { acts.push(Act::Insert("\n> Note: ".into())); }
                                    if word_small_btn(ui, None, "Drop Cap", false, "Enlarge first letter of active paragraph").clicked() { acts.push(Act::DropCap); }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Pen), "Signature", false, "Insert signature block").clicked() {
                                        acts.push(Act::Insert(format!("\n\n____________________________\nSignature · {}\n", chrono::Local::now().format("%Y-%m-%d"))));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Date & Time", false, "Insert current date & time").clicked() {
                                        acts.push(Act::Insert(chrono::Local::now().format("%B %-d, %Y · %H:%M").to_string()));
                                    }
                                    if word_small_btn(ui, None, "π Equation", false, "Insert live rendered LaTeX equation").clicked() { acts.push(Act::InsertEquation); }
                                    menu_pill(ui, &format!("rb_sym_{doc_id}"), crate::ui::icons::IconKind::Sparkles, "Symbol", |ui| {
                                        ui.set_min_width(220.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for &(sym, tip) in QUICK_SYMBOLS {
                                                if crate::ui::widgets::tool_chip(ui, sym, false).on_hover_text(tip).clicked() {
                                                    acts.push(Act::Insert(sym.to_owned()));
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                    });
                                });
                            });
                        });
                    }
                    3 => {
                        word_ribbon_group(ui, "Themes", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    for th in crate::engine::wordcraft::DocTheme::ALL.iter().take(4) {
                                        if word_small_btn(ui, None, th.label(), wd.theme == *th, "Apply document color theme to headings & accents").clicked() {
                                            wd.theme = *th;
                                            setup_dirty = true;
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    for th in crate::engine::wordcraft::DocTheme::ALL.iter().skip(4) {
                                        if word_small_btn(ui, None, th.label(), wd.theme == *th, "Apply document color theme to headings & accents").clicked() {
                                            wd.theme = *th;
                                            setup_dirty = true;
                                        }
                                    }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Style Sets", |ui| {
                            for set in DocStyleSet::ALL {
                                if word_small_btn(ui, None, set.label(), wd.style_set == set, "Apply document style set").clicked() {
                                    wd.style_set = set;
                                    let (sz, ls, after, mgs) = set.defaults();
                                    acts.push(Act::Spacing(ls));
                                    acts.push(Act::Size(sz));
                                    setup.para_after_pt = after;
                                    setup.margins_mm = mgs;
                                    setup_dirty = true;
                                }
                            }
                        });
                        word_ribbon_group(ui, "Spacing", |ui| {
                            for (lbl, ls) in [("Compact", 1.0f32), ("Normal", 1.15), ("Open", 1.5), ("Double", 2.0)] {
                                if word_small_btn(ui, None, lbl, (meta.line_spacing - ls).abs() < 0.04, "Paragraph line spacing").clicked() {
                                    acts.push(Act::Spacing(ls));
                                }
                            }
                        });
                        word_ribbon_group(ui, "Page Background", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    for (lbl, val) in [("None", ""), ("DRAFT", "DRAFT"), ("CONFIDENTIAL", "CONFIDENTIAL"), ("SAMPLE", "SAMPLE")] {
                                        if word_small_btn(ui, None, lbl, setup.watermark == val, "Toggle page watermark").clicked() {
                                            setup.watermark = val.to_owned();
                                            setup_dirty = true;
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    for (idx, name) in [(0u8, "White"), (1u8, "Warm Cream"), (2u8, "Dark Slate")] {
                                        if word_small_btn(ui, None, name, meta.paper == idx, name).clicked() { acts.push(Act::Paper(idx)); }
                                    }
                                    for (idx, name) in [(0u8, "No Border"), (1u8, "Hairline"), (2u8, "Box"), (3u8, "Double")] {
                                        if word_small_btn(ui, None, name, setup.page_border == idx, "Page border style").clicked() {
                                            setup.page_border = idx;
                                            setup_dirty = true;
                                        }
                                    }
                                });
                            });
                        });
                    }
                    4 => {
                        word_ribbon_group(ui, "Margins", |ui| {
                            for (lbl, m) in [("Normal", [25.4; 4]), ("Narrow", [12.7; 4]), ("Moderate", [25.4, 19.1, 25.4, 19.1]), ("Wide", [25.4, 50.8, 25.4, 50.8])] {
                                let on = (setup.margins_mm[1] - m[1]).abs() < 0.5 && (setup.margins_mm[0] - m[0]).abs() < 0.5;
                                if word_small_btn(ui, None, lbl, on, "Apply margin preset").clicked() {
                                    setup.margins_mm = m;
                                    setup_dirty = true;
                                }
                            }
                        });
                        word_ribbon_group(ui, "Page Setup", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Page), if setup.landscape { "Landscape" } else { "Portrait" }, setup.landscape, "Toggle page orientation").clicked() {
                                        setup.landscape = !setup.landscape;
                                        setup_dirty = true;
                                    }
                                    for (idx, name) in crate::engine::pagesetup::SIZE_NAMES.iter().enumerate() {
                                        if word_small_btn(ui, None, name, setup.size == idx as u8, "Paper size").clicked() {
                                            setup.size = idx as u8;
                                            setup_dirty = true;
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    for cols in 1u8..=3 {
                                        if word_small_btn(ui, None, &format!("{cols} Col"), setup.columns() == cols, "Text columns").clicked() {
                                            setup.columns = cols;
                                            setup_dirty = true;
                                        }
                                    }
                                    menu_pill(ui, &format!("rb_brk_{doc_id}"), crate::ui::icons::IconKind::AddPage, "Breaks", |ui| {
                                        if crate::ui::widgets::tool_chip(ui, "Page Break", false).clicked() {
                                            s.wc.push_block_undo(&wd.blocks);
                                            let id = wd.alloc_id();
                                            s.wc.active_block_idx = wd.insert_block_after(s.wc.active_block_idx, crate::engine::wordcraft::DocBlock::PageBreak { id });
                                            setup_dirty = true;
                                            ui.close_menu();
                                        }
                                        if crate::ui::widgets::tool_chip(ui, "Section (Next Page)", false).clicked() {
                                            s.wc.push_block_undo(&wd.blocks);
                                            let id = wd.alloc_id();
                                            s.wc.active_block_idx = wd.insert_block_after(s.wc.active_block_idx, crate::engine::wordcraft::DocBlock::SectionBreak { id, next_page: true, landscape: None, columns: None });
                                            setup_dirty = true;
                                            ui.close_menu();
                                        }
                                        if crate::ui::widgets::tool_chip(ui, "Section (Landscape)", false).clicked() {
                                            s.wc.push_block_undo(&wd.blocks);
                                            let id = wd.alloc_id();
                                            s.wc.active_block_idx = wd.insert_block_after(s.wc.active_block_idx, crate::engine::wordcraft::DocBlock::SectionBreak { id, next_page: true, landscape: Some(true), columns: None });
                                            setup_dirty = true;
                                            ui.close_menu();
                                        }
                                        if crate::ui::widgets::tool_chip(ui, "Section (Continuous · 2 Col)", false).clicked() {
                                            s.wc.push_block_undo(&wd.blocks);
                                            let id = wd.alloc_id();
                                            s.wc.active_block_idx = wd.insert_block_after(s.wc.active_block_idx, crate::engine::wordcraft::DocBlock::SectionBreak { id, next_page: false, landscape: None, columns: Some(2) });
                                            setup_dirty = true;
                                            ui.close_menu();
                                        }
                                    });
                                });
                            });
                        });
                        word_ribbon_group(ui, "Paragraph & Flow", |ui| {
                            if word_small_btn(ui, None, "Line #", setup.line_numbers, "Show continuous line numbers").clicked() {
                                setup.line_numbers = !setup.line_numbers;
                                setup_dirty = true;
                            }
                            if word_small_btn(ui, None, "Hyphenation", setup.hyphenation, "Enable automatic hyphenation hints").clicked() {
                                setup.hyphenation = !setup.hyphenation;
                                setup_dirty = true;
                            }
                            if word_small_btn(ui, None, "Widow/Orphan", setup.widow_orphan, "Prevent stranded lines across page breaks").clicked() {
                                setup.widow_orphan = !setup.widow_orphan;
                                setup_dirty = true;
                            }
                            if word_small_btn(ui, None, "Paragraph…", s.wc.drawer == WordDrawer::Paragraph, "Per-paragraph alignment, spacing & indents").clicked() {
                                s.wc.drawer = if s.wc.drawer == WordDrawer::Paragraph { WordDrawer::None } else { WordDrawer::Paragraph };
                            }
                            if word_small_btn(ui, None, "Page Setup…", false, "Full page setup dialog").clicked() {
                                acts.push(Act::Insert("\u{1}pagesetup".into()));
                            }
                        });
                    }
                    5 => {
                        word_ribbon_group(ui, "Table of Contents", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::List, "Contents", false, "Insert Table of Contents from headings").clicked() {
                                acts.push(Act::Insert("\u{1}toc".into()));
                            }
                        });
                        word_ribbon_group(ui, "Footnotes", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Bookmark, "Footnote", false, "Insert numbered footnote").clicked() {
                                acts.push(Act::Insert("\u{1}footnote".into()));
                            }
                            if word_small_btn(ui, None, "Endnote", false, "Insert endnote reference").clicked() {
                                acts.push(Act::Insert(" [endnote] ".into()));
                            }
                        });
                        word_ribbon_group(ui, "Citations", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    let prev_cs = wd.citation_style;
                                    egui::ComboBox::from_id_salt(("rb_cite_style", doc_id))
                                        .width(92.0)
                                        .selected_text(wd.citation_style.label())
                                        .show_ui(ui, |ui| {
                                            for st in CitationStyle::ALL {
                                                ui.selectable_value(&mut wd.citation_style, st, st.label());
                                            }
                                        });
                                    if wd.citation_style != prev_cs { setup_dirty = true; }
                                    if word_small_btn(ui, None, "Manage Sources", s.wc.drawer == WordDrawer::Sources, "Manage bibliography sources").clicked() {
                                        s.wc.drawer = if s.wc.drawer == WordDrawer::Sources { WordDrawer::None } else { WordDrawer::Sources };
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Insert Citation", false, "Insert inline citation for first source").clicked() {
                                        if let Some(src) = wd.sources.first() {
                                            acts.push(Act::Insert(format!(" {}", src.format_inline(wd.citation_style, 1))));
                                        } else {
                                            s.wc.drawer = WordDrawer::Sources;
                                        }
                                    }
                                    if word_small_btn(ui, None, "Bibliography", false, "Insert formatted Bibliography").clicked() {
                                        let bib = format_bibliography(&wd.sources, wd.citation_style);
                                        if bib.is_empty() { s.wc.drawer = WordDrawer::Sources; } else { acts.push(Act::Insert(bib)); }
                                    }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Captions & Index", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Caption", false, "Insert figure/table caption").clicked() { acts.push(Act::Insert("\nFigure 1: Caption description\n".into())); }
                                    if word_small_btn(ui, None, "Table of Figures", false, "Insert Table of Figures").clicked() { acts.push(Act::Insert("\u{1}tof".into())); }
                                    if word_small_btn(ui, None, "Mark Entry", false, "Mark index term").clicked() { acts.push(Act::Insert(" [index:Term]".into())); }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Insert Index", false, "Generate alphabetical index").clicked() { acts.push(Act::Insert("\u{1}index".into())); }
                                    if word_small_btn(ui, None, "Cross-ref", s.wc.drawer == WordDrawer::CrossRef, "Insert live cross-reference to Heading/Bookmark/Table/Figure").clicked() {
                                        s.wc.drawer = if s.wc.drawer == WordDrawer::CrossRef { WordDrawer::None } else { WordDrawer::CrossRef };
                                    }
                                    if word_small_btn(ui, None, "Mark Citation", false, "Mark citation for Table of Authorities").clicked() { acts.push(Act::Insert(" [toa:Authority]".into())); }
                                    if word_small_btn(ui, None, "Authorities", false, "Insert Table of Authorities").clicked() { acts.push(Act::Insert("\u{1}toa".into())); }
                                });
                            });
                        });
                    }
                    6 => {
                        word_ribbon_group(ui, "Create", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Page, "Envelopes", s.wc.drawer == WordDrawer::Envelopes, "Format mailing envelope or 3×2 label sheet").clicked() {
                                s.wc.drawer = if s.wc.drawer == WordDrawer::Envelopes { WordDrawer::None } else { WordDrawer::Envelopes };
                            }
                            if word_big_btn(ui, crate::ui::icons::IconKind::TextBox, "Letter", false, "Insert mail-merge letter template").clicked() {
                                acts.push(Act::Insert("Dear «FirstName» «LastName»,\n\nThank you for connecting with «Company».\n\nBest regards,\n".into()));
                            }
                        });
                        word_ribbon_group(ui, "Mail Merge", |ui| {
                            if word_small_btn(ui, Some(crate::ui::icons::IconKind::DatabaseGrid), "Recipients (CSV)", s.wc.drawer == WordDrawer::MailMerge, "Edit CSV recipient list & merge fields").clicked() {
                                s.wc.drawer = if s.wc.drawer == WordDrawer::MailMerge { WordDrawer::None } else { WordDrawer::MailMerge };
                            }
                            if word_small_btn(ui, None, "Greeting Line", false, "Insert greeting merge fields").clicked() {
                                acts.push(Act::Insert("Dear «FirstName» «LastName»,\n".into()));
                            }
                            for hdr in s.wc.mail_table.headers.iter().take(4) {
                                if word_small_btn(ui, None, &format!("«{hdr}»"), false, "Insert merge field").clicked() {
                                    acts.push(Act::Insert(format!("«{hdr}»")));
                                }
                            }
                            if word_small_btn(ui, None, if s.wc.mail_preview { "Preview: On" } else { "Preview Results" }, s.wc.mail_preview, "Preview merged record in Mail Merge drawer").clicked() {
                                s.wc.mail_preview = !s.wc.mail_preview;
                                if s.wc.mail_preview { s.wc.drawer = WordDrawer::MailMerge; }
                            }
                        });
                    }
                    7 => {
                        word_ribbon_group(ui, "Proofing", |ui| {
                            let mut ac = crate::engine::autocorrect::global_options();
                            if word_big_btn(ui, crate::ui::icons::IconKind::Sparkles, if ac.enabled { "Autocorrect" } else { "Spellcheck" }, ac.enabled, "Toggle local sentence-cached Autocorrect").clicked() {
                                ac.enabled = !ac.enabled;
                                crate::engine::autocorrect::set_global_options(ac);
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Smart Quotes", s.wc.smart_autoformat, "AutoFormat curly quotes, em-dashes & symbols").clicked() {
                                        s.wc.smart_autoformat = !s.wc.smart_autoformat;
                                        if s.wc.smart_autoformat { acts.push(Act::ApplyAutoFormat); }
                                    }
                                    if word_small_btn(ui, None, "Thesaurus", s.wc.drawer == WordDrawer::Thesaurus, "Look up synonyms").clicked() {
                                        s.wc.drawer = if s.wc.drawer == WordDrawer::Thesaurus { WordDrawer::None } else { WordDrawer::Thesaurus };
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Accessibility", s.wc.drawer == WordDrawer::Accessibility, "Run WCAG & structure accessibility check").clicked() {
                                        s.wc.drawer = if s.wc.drawer == WordDrawer::Accessibility { WordDrawer::None } else { WordDrawer::Accessibility };
                                    }
                                    if word_small_btn(ui, Some(crate::ui::icons::IconKind::Translate), "Translate", false, "Open local translator").clicked() { acts.push(Act::TranslateDoc); }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Tracking", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Pen, "Track Changes", wd.track_changes, "Track document revisions").clicked() {
                                wd.track_changes = !wd.track_changes;
                                if wd.track_changes { s.wc.drawer = WordDrawer::Reviewing; }
                                setup_dirty = true;
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                let prev_mm = wd.markup_mode;
                                egui::ComboBox::from_id_salt(("rb_markup_mode", doc_id))
                                    .width(96.0)
                                    .selected_text(wd.markup_mode.label())
                                    .show_ui(ui, |ui| {
                                        for m in MarkupMode::ALL {
                                            ui.selectable_value(&mut wd.markup_mode, m, m.label());
                                        }
                                    });
                                if wd.markup_mode != prev_mm { setup_dirty = true; }
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Reviewing Pane", s.wc.drawer == WordDrawer::Reviewing, "Review, Accept or Reject tracked changes").clicked() {
                                        s.wc.drawer = if s.wc.drawer == WordDrawer::Reviewing { WordDrawer::None } else { WordDrawer::Reviewing };
                                    }
                                    if word_small_btn(ui, None, "Compare", s.wc.drawer == WordDrawer::Compare, "Compare against a revised text").clicked() {
                                        s.wc.drawer = if s.wc.drawer == WordDrawer::Compare { WordDrawer::None } else { WordDrawer::Compare };
                                    }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Study", |ui| {
                            if word_big_btn(ui, crate::ui::icons::IconKind::Lightbulb, "Summarize", false, "Local document summary").clicked() { acts.push(Act::Summarize(4)); }
                            if word_big_btn(ui, crate::ui::icons::IconKind::Flashcards, "Flashcards", false, "Generate study flashcards from Term: Definition lines").clicked() { acts.push(Act::Cards); }
                        });
                    }
                    _ => {
                        word_ribbon_group(ui, "Views", |ui| {
                            for vm in DocViewMode::ALL {
                                if word_small_btn(ui, Some(crate::ui::icons::IconKind::ReadOnly), vm.label(), s.wc.view_mode == vm, "Switch document layout mode").clicked() {
                                    s.wc.view_mode = vm;
                                    let rm_id = egui::Id::new(("text_editor_read_mode", doc_id));
                                    ui.ctx().data_mut(|d| d.insert_temp(rm_id, vm == DocViewMode::ReadMode));
                                }
                            }
                            if word_big_btn(ui, crate::ui::icons::IconKind::Present, "Focus", s.wc.focus_mode, "Distraction-free full focus mode").clicked() {
                                s.wc.focus_mode = !s.wc.focus_mode;
                            }
                            if word_small_btn(ui, None, "Switch Page", meta.paper == 2, "Toggle Dark Slate / White page surface").clicked() {
                                acts.push(Act::Paper(if meta.paper == 2 { 0 } else { 2 }));
                            }
                        });
                        word_ribbon_group(ui, "Show", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Ruler", s.wc.show_ruler, "Show horizontal cm & margin ruler").clicked() { s.wc.show_ruler = !s.wc.show_ruler; }
                                    if word_small_btn(ui, None, "Gridlines", s.wc.show_gridlines, "Show subtle page alignment gridlines").clicked() { s.wc.show_gridlines = !s.wc.show_gridlines; }
                                    if word_small_btn(ui, None, "Navigation Pane", s.wc.show_nav_pane, "Show left Headings & Bookmarks sidebar").clicked() { s.wc.show_nav_pane = !s.wc.show_nav_pane; }
                                });
                                ui.horizontal(|ui| {
                                    if word_small_btn(ui, None, "Side to Side", s.wc.side_by_side, "Two-page book spread layout").clicked() { s.wc.side_by_side = !s.wc.side_by_side; }
                                    if word_small_btn(ui, None, "Split", s.wc.split_pane, "Split viewport to reference top of document while editing").clicked() { s.wc.split_pane = !s.wc.split_pane; }
                                });
                            });
                        });
                        word_ribbon_group(ui, "Zoom", |ui| {
                            ui.add(crate::ui::widgets::LiquidSlider::new(&mut s.zoom, 0.6..=2.0).step_by(0.05).show_value(false).width(96.0));
                            if word_small_btn(ui, None, &format!("{}%", (s.zoom * 100.0).round() as u32), false, "Reset zoom to 100%").clicked() {
                                s.zoom = 1.0;
                            }
                            if word_small_btn(ui, None, "Page Width", false, "Fit page to viewport width").clicked() {
                                s.zoom = 1.25;
                            }
                        });
                    }
                }
            });
            });
            }
        });

    let ctx = ui.ctx().clone();
    let pid = egui::Id::new(("notesys_text_panel", doc_id));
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
        let screen = ctx.screen_rect();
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
                Frame::new()
                    .fill(card_fill())
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0_f32, border_subtle()))
                    .shadow(Shadow {
                        offset: [0, 14],
                        blur: 40,
                        spread: 2,
                        color: Color32::from_black_alpha(48),
                    })
                    .show(ui, |ui| {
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
                egui::ComboBox::from_id_salt("rt_font")
                    .width(150.0)
                    .selected_text(FontBook::name_of(eff_font))
                    .show_ui(ui, |ui| {
                        for (id, name, _) in CATALOG {
                            if fb.available(*id) || *id == 1 {
                                // Each family is drawn in its own typeface, so the list is its own preview.
                                let label =
                                    RichText::new(*name).size(16.0).family(fb.family(*id, 0));
                                if ui.selectable_label(eff_font == *id, label).clicked() {
                                    acts.push(Act::Font(*id));
                                }
                            }
                        }
                    });
                let eff_size = if cur.size_pt == 0 {
                    meta.default_size_pt
                } else {
                    cur.size_pt
                };
                egui::ComboBox::from_id_salt("rt_size")
                    .width(56.0)
                    .selected_text(format!("{eff_size}"))
                    .show_ui(ui, |ui| {
                        for sz in SIZES {
                            if ui
                                .selectable_label(eff_size == sz, format!("{sz}"))
                                .clicked()
                            {
                                acts.push(Act::Size(sz));
                            }
                        }
                    });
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
        .fill(fill_soft())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let (matches, find_err): (Arc<[(usize, usize)]>, Option<String>) =
                match s.find_cached(text) {
                    Ok(m) => (m, None),
                    Err(e) => (Arc::from([]), Some(e.to_owned())),
                };
            ui.horizontal(|ui| {
                ui.label("Find");
                let r = ui.add(egui::TextEdit::singleline(&mut s.find).desired_width(180.0));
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
                if (crate::ui::widgets::tool_chip(ui, "Next", false).clicked() || enter)
                    && !matches.is_empty()
                {
                    s.match_idx = (s.match_idx + 1) % matches.len();
                    s.jump = Some(matches[s.match_idx]);
                }
                if crate::ui::widgets::tool_chip(ui, "Prev", false).clicked() && !matches.is_empty()
                {
                    s.match_idx = (s.match_idx + matches.len() - 1) % matches.len();
                    s.jump = Some(matches[s.match_idx]);
                }
                if crate::ui::widgets::tool_chip(ui, "Aa", s.match_case)
                    .on_hover_text("Match case")
                    .clicked()
                {
                    s.match_case = !s.match_case;
                }
                if crate::ui::widgets::tool_chip(ui, "ab", s.whole_word)
                    .on_hover_text("Whole words")
                    .clicked()
                {
                    s.whole_word = !s.whole_word;
                }
                if crate::ui::widgets::tool_chip(ui, ".*", s.use_regex)
                    .on_hover_text("Regular expression")
                    .clicked()
                {
                    s.use_regex = !s.use_regex;
                }
                if s.replace_open {
                    ui.separator();
                    ui.label("Replace");
                    ui.add(egui::TextEdit::singleline(&mut s.replace).desired_width(150.0));
                    if crate::ui::widgets::tool_chip(ui, "Replace", false).clicked()
                        && !matches.is_empty()
                    {
                        acts.push(Act::Insert("\u{1}replace_one".into()));
                    }
                    if crate::ui::widgets::tool_chip(ui, "Replace All", true).clicked() {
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
