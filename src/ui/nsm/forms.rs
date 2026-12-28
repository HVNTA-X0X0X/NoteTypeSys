//! NSM UI form inputs, date/time/number pickers, pagination, splitters, and selection controls.

use super::ButtonVariant;
use super::StackBuf;
use super::button;
use super::frame_dt;
use super::motion_pref;
use super::paint_nsm_focus_ring;
use super::paint_nsm_surface;
use super::role_font;
use super::widgets::close_button;
use crate::perf::RepaintTier;
use crate::perf::request_repaint_tier;
use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::motion as ui_motion;
use crate::ui::spoken::Tip as _;
use crate::ui::theme::border_subtle;
use crate::ui::theme::design_palette;
use crate::ui::theme::fill_control;
use crate::ui::theme::mono_family;
use crate::ui::theme::text_muted;
use crate::ui::theme::text_primary;
use crate::ui::theme::token_color;
use crate::ui::theme::{accent_color, accent_ink};
use egui::Align2;
use egui::Color32;
use egui::CornerRadius;
use egui::Frame;
use egui::Id;
use egui::Margin;
use egui::Rect;
use egui::Response;
use egui::RichText;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use egui::pos2;
use egui::vec2;
use notesys_design_system::motion::SpringSpec;
use notesys_design_system::motion::SpringState;
use notesys_design_system::nsm::TypeRole;

/// A date that can be typed, or picked from a month that opens below it.
pub fn date_field(ui: &mut Ui, id: Id, label: &str, value: &mut String) -> bool {
    use chrono::NaiveDate;

    let read = |s: &str| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok();
    let mut changed = false;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            let open = button(
                ui,
                "open",
                Some(IconKind::Calendar),
                "",
                ButtonVariant::Ghost,
                28.0,
            );
            let picked = egui::Popup::from_toggle_button_response(&open)
                .gap(6.0)
                .frame(egui::Frame::NONE)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    let day = crate::ui::surfaces::frame(
                        ui,
                        16,
                        crate::ui::surfaces::Elevation::Popover,
                        egui::Margin::same(12),
                        |ui| {
                            crate::ui::day_picker::DayPicker::new(id.with("days"))
                                .day(read(value))
                                .show(ui)
                        },
                    )
                    .inner;
                    if day.is_some() && ui.input(|i| i.pointer.any_released()) {
                        ui.close();
                    }
                    day
                })
                .and_then(|r| r.inner);
            if let Some(day) = picked {
                *value = day.format("%Y-%m-%d").to_string();
                changed = true;
            }
            let input = ui.add(
                crate::ui::theme::line_edit(value)
                    .hint_text(crate::i18n::say("YYYY-MM-DD"))
                    .desired_width(ui.available_width().clamp(32.0, 96.0)),
            );
            input.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
            changed |= input.changed();
            if !value.trim().is_empty() && read(value).is_none() {
                input.tip("Enter a date such as 2026-03-14.");
            }
        });
    });
    changed
}

/// Notebook pagination with a stretchable selection, pointer scrub, and a bounded release fling.
pub fn pagination(ui: &mut Ui, id: Id, current: usize, total: usize) -> Option<usize> {
    if total < 2 {
        return None;
    }
    let current = current.clamp(1, total);
    let compact = ui.available_width() < 272.0;
    let count = if ui.available_width() >= 176.0 { 5 } else { 3 };
    let count = count.min(total);
    let first = current
        .saturating_sub(count / 2)
        .clamp(1, (total.saturating_sub(count) + 1).max(1));
    let mut chosen = None;
    ui.push_id(id, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(current > 1, |ui| {
                    button(
                        ui,
                        id.with("previous"),
                        Some(IconKind::ChevronLeft),
                        "",
                        ButtonVariant::Ghost,
                        28.0,
                    )
                    .tip("Previous page")
                })
                .inner
                .clicked()
            {
                chosen = Some(current - 1);
            }

            let cell = if compact { 20.0 } else { 36.0 };
            let (track, response) =
                ui.allocate_exact_size(vec2(cell * count as f32, 32.0), Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Slider,
                    ui.is_enabled(),
                    crate::i18n::fill("Page {current} of {total}", &[&current, &total]),
                )
            });
            let drag_id = id.with("scrub");
            let mut scrub = ui.data(|data| data.get_temp::<(f32, f32)>(drag_id));
            if response.dragged() {
                let delta = response.drag_delta().x / cell;
                let last = scrub.unwrap_or((0.0, 0.0));
                scrub = Some((delta, ((delta - last.0) / frame_dt(ui)).clamp(-20.0, 20.0)));
            }
            if response.drag_stopped() {
                if let Some((offset, velocity)) = scrub.take() {
                    let travel = offset + (velocity * 0.08).clamp(-2.0, 2.0);
                    chosen = Some((current as f32 + travel).round() as usize)
                        .map(|page| page.clamp(1, total));
                }
            } else if response.clicked()
                && let Some(point) = response.interact_pointer_pos()
            {
                let index = ((point.x - track.left()) / cell).floor() as usize;
                chosen = Some(first + index.min(count - 1));
            }
            ui.data_mut(|data| {
                if let Some(scrub) = scrub {
                    data.insert_temp(drag_id, scrub);
                } else {
                    data.remove::<(f32, f32)>(drag_id);
                }
            });
            if response.has_focus() {
                use egui::{Key, Modifiers};
                let key_target = ui.input_mut(|input| {
                    if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                        Some(current.saturating_sub(1).max(1))
                    } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                        Some(current.saturating_add(1).min(total))
                    } else if input.consume_key(Modifiers::NONE, Key::Home) {
                        Some(1)
                    } else if input.consume_key(Modifiers::NONE, Key::End) {
                        Some(total)
                    } else {
                        None
                    }
                });
                chosen = key_target.or(chosen);
            }
            let (position, flow) = if let Some((offset, velocity)) = scrub {
                (
                    (current as f32 + offset)
                        .clamp(first as f32 - 0.15, (first + count - 1) as f32 + 0.15),
                    velocity,
                )
            } else {
                (chosen.unwrap_or(current) as f32, 0.0)
            };
            let spring_id = id.with("liquid_edges");
            let mut edges = ui
                .data(|data| data.get_temp::<(SpringState, SpringState)>(spring_id))
                .unwrap_or((
                    SpringState::at(current as f32 - 0.41),
                    SpringState::at(current as f32 + 0.41),
                ));
            let dt = frame_dt(ui);
            let pref = motion_pref(ui);
            let trailing = (flow * 0.028).clamp(-0.38, 0.38);
            let left = edges.0.step(
                position - 0.41 + trailing.min(0.0),
                SpringSpec::QUICK,
                dt,
                pref,
            );
            let right = edges.1.step(
                position + 0.41 + trailing.max(0.0),
                SpringSpec::QUICK,
                dt,
                pref,
            );
            if left || right {
                request_repaint_tier(RepaintTier::Continuous);
            }
            ui.data_mut(|data| data.insert_temp(spring_id, edges));
            let x = |page: f32| track.left() + (page - first as f32 + 0.5) * cell;
            let painter = ui.painter();
            paint_nsm_surface(
                painter,
                track,
                12,
                fill_control(),
                border_subtle(),
                16,
                crate::ui::theme::focus_shown(&response),
            );
            let blob = Rect::from_min_max(
                pos2(x(edges.0.value.min(edges.1.value)), track.top() + 3.0),
                pos2(x(edges.0.value.max(edges.1.value)), track.bottom() - 3.0),
            )
            .intersect(track.shrink(2.0));
            if blob.is_positive() {
                painter.rect_filled(blob, 12.0, accent_color());
            }
            for page in first..first + count {
                let location = pos2(x(page as f32), track.center().y);
                let color = if blob.contains(location) {
                    crate::ui::theme::on_accent()
                } else {
                    text_primary()
                };
                if compact {
                    painter.circle_filled(location, 2.5, color);
                } else {
                    use std::fmt::Write as _;
                    let mut pbuf = StackBuf::<16>::new();
                    let _ = write!(pbuf, "{page}");
                    painter.text(
                        location,
                        Align2::CENTER_CENTER,
                        pbuf.as_str(),
                        role_font(TypeRole::MonoCaption),
                        color,
                    );
                }
            }
            if ui
                .add_enabled_ui(current < total, |ui| {
                    button(
                        ui,
                        id.with("next"),
                        Some(IconKind::ChevronRight),
                        "",
                        ButtonVariant::Ghost,
                        28.0,
                    )
                    .tip("Next page")
                })
                .inner
                .clicked()
            {
                chosen = Some(current + 1);
            }
        });
    });
    chosen
}

/// Resize a split workspace with pointer drag or focused keyboard controls.
pub fn splitter(ui: &mut Ui, id: Id, rect: Rect, top_to_bottom: bool, span: f32, ratio: &mut f32) {
    let extra = if top_to_bottom {
        vec2(0.0, 4.0)
    } else {
        vec2(4.0, 0.0)
    };
    let response = ui.interact(rect.expand2(extra), id, Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Slider,
            ui.is_enabled(),
            crate::i18n::say("Resize split view"),
        )
    });
    let engaged = response.hovered() || response.dragged();
    if engaged {
        ui.ctx().set_cursor_icon(if top_to_bottom {
            egui::CursorIcon::ResizeVertical
        } else {
            egui::CursorIcon::ResizeHorizontal
        });
    }
    if response.double_clicked() {
        *ratio = 0.5;
    } else if response.dragged() {
        let delta = response.drag_delta();
        let offset = if top_to_bottom { delta.y } else { delta.x };
        *ratio = (*ratio + offset / span.max(1.0)).clamp(0.15, 0.85);
    }
    if response.has_focus() {
        let (decrease, increase) = if top_to_bottom {
            (egui::Key::ArrowUp, egui::Key::ArrowDown)
        } else {
            (egui::Key::ArrowLeft, egui::Key::ArrowRight)
        };
        ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, decrease) {
                *ratio = (*ratio - 0.025).max(0.15);
            }
            if input.consume_key(egui::Modifiers::NONE, increase) {
                *ratio = (*ratio + 0.025).min(0.85);
            }
            if input.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                *ratio = 0.15;
            }
            if input.consume_key(egui::Modifiers::NONE, egui::Key::End) {
                *ratio = 0.85;
            }
        });
    }

    let target = if response.dragged() {
        1.0
    } else if engaged || response.has_focus() {
        0.55
    } else {
        0.0
    };
    let spring_id = id.with("grip_spring");
    let mut spring = ui
        .data(|data| data.get_temp::<SpringState>(spring_id))
        .unwrap_or_else(|| SpringState::at(0.0));
    if spring.step(target, SpringSpec::QUICK, frame_dt(ui), motion_pref(ui)) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.data_mut(|data| data.insert_temp(spring_id, spring));
    let intensity = spring.value.clamp(0.0, 1.0);
    let length = 26.0 + 20.0 * intensity;
    let width = 3.0 + 2.0 * intensity;
    let grip = Rect::from_center_size(
        rect.center(),
        if top_to_bottom {
            vec2(length, width)
        } else {
            vec2(width, length)
        },
    );
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, border_subtle());
    painter.rect_filled(
        grip,
        4.0,
        text_muted().lerp_to_gamma(accent_color(), intensity),
    );
    if crate::ui::theme::focus_shown(&response) {
        paint_nsm_focus_ring(painter, grip, 4.0);
    }
}

// =================================================================================================
// Complete Unified NSM UI Desktop Control Library (Honest + BoardUI + Nexus + Kokonut Parity)
// =================================================================================================

pub fn checkbox(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    checked: &mut bool,
    label: &str,
) -> Response {
    let pal = design_palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, mut r) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *checked, label)
        });
        if r.clicked()
            || (r.has_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)))
        {
            *checked = !*checked;
            r.mark_changed();
        }
        if ui.is_rect_visible(rect) {
            let cid = ui.scope_id().with((&id_salt, "nsm_chk_sp"));
            let mut sp = ui.ctx().data_mut(|d| {
                d.get_temp::<SpringState>(cid)
                    .unwrap_or_else(|| SpringState::at(if *checked { 1.0 } else { 0.0 }))
            });
            if sp.step(
                if *checked { 1.0 } else { 0.0 },
                SpringSpec::QUICK,
                frame_dt(ui),
                motion_pref(ui),
            ) {
                request_repaint_tier(RepaintTier::Continuous);
            }
            ui.ctx().data_mut(|d| d.insert_temp(cid, sp));
            let k = sp.value.clamp(0.0, 1.0);
            let sc = ui_motion::press_scale(
                ui.ctx(),
                cid.with("prs"),
                r.is_pointer_button_down_on(),
                false,
            );
            let body = rect.scale_from_center(sc);
            let p = ui.painter();
            let bg = token_color(pal.surface_secondary).lerp_to_gamma(accent_color(), k);
            let bd = token_color(pal.border_strong).lerp_to_gamma(accent_color(), k);
            paint_nsm_surface(
                p,
                body,
                4,
                bg,
                bd,
                (24.0 * k) as u8,
                crate::ui::theme::focus_shown(&r),
            );
            if k > 0.15 {
                let icon_r = body.shrink(3.0).scale_from_center(0.65 + 0.35 * k);
                paint_icon(p, icon_r, IconKind::Check, Color32::WHITE.gamma_multiply(k));
            }
        }
        if !label.is_empty()
            && ui
                .add(
                    egui::Label::new(RichText::new(label).size(12.5).color(text_primary()))
                        .sense(Sense::click()),
                )
                .clicked()
        {
            *checked = !*checked;
            r.mark_changed();
        }
        let _ = id_salt;
        r
    })
    .inner
}

pub fn input_group(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    prefix: IconKind,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let pal = design_palette();
    Frame::new()
        .fill(token_color(pal.surface_secondary))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 4))
        .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
        .show(ui, |ui| {
            // 20 px of content and 4 px padding: as tall as the buttons beside it.
            ui.spacing_mut().interact_size.y = 20.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_icon(ui.painter(), ir, prefix, text_muted());
                let mut resp = ui.add(
                    crate::ui::theme::line_edit(value)
                        .frame(egui::Frame::NONE)
                        .hint_text(hint)
                        .desired_width((width - 48.0).max(80.0)),
                );
                if !value.is_empty()
                    && close_button(ui, ("in_clr", id_salt), crate::i18n::say("Clear")).clicked()
                {
                    value.clear();
                    resp.mark_changed();
                }
                resp
            })
            .inner
        })
        .inner
}

pub fn token_input(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    tags: &mut Vec<String>,
    draft: &mut String,
    hint: &str,
    framed: bool,
) -> bool {
    let mut changed = false;
    let pal = design_palette();
    ui.push_id(id_salt, |ui| {
        let frame = if framed {
            Frame::new()
                .fill(token_color(pal.surface_secondary))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 4))
                .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
        } else {
            Frame::new()
        };
        frame.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                let mut remove_idx = None;
                for (i, tag) in tags.iter().enumerate() {
                    Frame::new()
                        .fill(accent_color().gamma_multiply(0.14))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label(
                                    RichText::new(tag)
                                        .size(11.5)
                                        .family(mono_family())
                                        .color(accent_ink()),
                                );
                                if button(
                                    ui,
                                    ("rm_tok", i),
                                    Some(IconKind::Close),
                                    "",
                                    ButtonVariant::Ghost,
                                    18.0,
                                )
                                .clicked()
                                {
                                    remove_idx = Some(i);
                                }
                            });
                        });
                }
                if let Some(ri) = remove_idx {
                    tags.remove(ri);
                    changed = true;
                }
                let te = ui.add(
                    crate::ui::theme::line_edit(draft)
                        .frame(egui::Frame::NONE)
                        .hint_text(hint)
                        .desired_width(110.0),
                );
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let t = draft.trim().to_owned();
                    if !t.is_empty() && !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                        tags.push(t);
                        draft.clear();
                        changed = true;
                    }
                }
            });
        });
    });
    changed
}
