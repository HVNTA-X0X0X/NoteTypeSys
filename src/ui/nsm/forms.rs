//! NSM UI form inputs, date/time/number pickers, pagination, splitters, and selection controls.

use super::ButtonVariant;
use super::StackBuf;
use super::button;
use super::button_group;
use super::card;
use super::contains_ascii_ci;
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
use crate::ui::theme::accent_color;
use crate::ui::theme::border_subtle;
use crate::ui::theme::design_palette;
use crate::ui::theme::fill_control;
use crate::ui::theme::is_dark;
use crate::ui::theme::mono_family;
use crate::ui::theme::semibold_family;
use crate::ui::theme::sidebar_active;
use crate::ui::theme::text_muted;
use crate::ui::theme::text_primary;
use crate::ui::theme::text_secondary;
use crate::ui::theme::token_color;
use egui::Align2;
use egui::Color32;
use egui::CornerRadius;
use egui::FontId;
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
use notesys_design_system::nsm::ControlStatus;
use notesys_design_system::nsm::TypeRole;

/// An editable date with a month popover. Existing text remains editable and is
/// preserved when the calendar is dismissed.
pub fn date_field(ui: &mut Ui, id: Id, label: &str, value: &mut String) -> bool {
    use chrono::{Datelike, Days, Local, Months, NaiveDate};

    let mut changed = false;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            let today = Local::now().date_naive();
            let selected = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok();
            let day_focus_id = id.with("focus_calendar_day");
            let calendar = ui.menu_button("Calendar", |ui| {
                let month_id = id.with("visible_month");
                let initial = selected.unwrap_or(today);
                let Some(initial_month) = initial.with_day(1) else {
                    return;
                };
                let mut month = ui
                    .data(|data| data.get_temp::<NaiveDate>(month_id))
                    .unwrap_or(initial_month);
                ui.set_min_width(244.0);
                ui.horizontal(|ui| {
                    let prev = button(
                        ui,
                        id.with("previous_month"),
                        Some(IconKind::ChevronLeft),
                        "",
                        ButtonVariant::Ghost,
                        28.0,
                    )
                    .on_hover_text("Previous month");
                    let next = button(
                        ui,
                        id.with("next_month"),
                        Some(IconKind::ChevronRight),
                        "",
                        ButtonVariant::Ghost,
                        28.0,
                    )
                    .on_hover_text("Next month");
                    if prev.clicked()
                        && let Some(date) = month.checked_sub_months(Months::new(1))
                    {
                        month = date;
                    }
                    if next.clicked()
                        && let Some(date) = month.checked_add_months(Months::new(1))
                    {
                        month = date;
                    }
                    {
                        use std::fmt::Write as _;
                        let mut mb = StackBuf::<32>::new();
                        let _ = write!(mb, "{}", month.format("%B %Y"));
                        ui.label(RichText::new(mb.as_str()).strong());
                    }
                });
                ui.data_mut(|data| data.insert_temp(month_id, month));
                let focus_day = ui.data_mut(|data| {
                    let day = data.get_temp::<NaiveDate>(day_focus_id);
                    data.remove::<NaiveDate>(day_focus_id);
                    day
                });

                let leading = i64::from(month.weekday().num_days_from_monday());
                egui::Grid::new(id.with("month_grid"))
                    .spacing(vec2(4.0, 4.0))
                    .show(ui, |ui| {
                        for weekday in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                            ui.label(RichText::new(weekday).size(10.0).color(text_muted()));
                        }
                        ui.end_row();
                        for row in 0..6 {
                            for column in 0..7 {
                                let offset = row * 7 + column - leading;
                                let day = (offset >= 0)
                                    .then(|| month.checked_add_days(Days::new(offset as u64)))
                                    .flatten()
                                    .filter(|day| day.month() == month.month());
                                if let Some(day) = day {
                                    let variant = if selected == Some(day) {
                                        ButtonVariant::Primary
                                    } else if day == today {
                                        ButtonVariant::Secondary
                                    } else {
                                        ButtonVariant::Ghost
                                    };
                                    let mut day_buf = StackBuf::<4>::new();
                                    {
                                        use std::fmt::Write as _;
                                        let _ = write!(day_buf, "{}", day.day());
                                    }
                                    let response = button(
                                        ui,
                                        (id, day),
                                        None,
                                        day_buf.as_str(),
                                        variant,
                                        28.0,
                                    )
                                    .on_hover_ui(|ui| {
                                        use std::fmt::Write as _;
                                        let mut db = StackBuf::<16>::new();
                                        let _ = write!(
                                            db,
                                            "{:04}-{:02}-{:02}",
                                            day.year(),
                                            day.month(),
                                            day.day()
                                        );
                                        ui.label(db.as_str());
                                    });
                                    if focus_day == Some(day) {
                                        response.request_focus();
                                    }
                                    if response.has_focus() {
                                        use egui::{Key, Modifiers};
                                        let navigation = ui.input_mut(|i| {
                                            if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                                                day.checked_sub_days(Days::new(1))
                                            } else if i
                                                .consume_key(Modifiers::NONE, Key::ArrowRight)
                                            {
                                                day.checked_add_days(Days::new(1))
                                            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                                                day.checked_sub_days(Days::new(7))
                                            } else if i.consume_key(Modifiers::NONE, Key::ArrowDown)
                                            {
                                                day.checked_add_days(Days::new(7))
                                            } else if i.consume_key(Modifiers::NONE, Key::PageUp) {
                                                day.checked_sub_months(Months::new(1))
                                            } else if i.consume_key(Modifiers::NONE, Key::PageDown)
                                            {
                                                day.checked_add_months(Months::new(1))
                                            } else {
                                                None
                                            }
                                        });
                                        if let Some(target) = navigation
                                            && let Some(next_month) = target.with_day(1)
                                        {
                                            ui.data_mut(|data| {
                                                data.insert_temp(day_focus_id, target);
                                                data.insert_temp(month_id, next_month);
                                            });
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                    if response.clicked() {
                                        use std::fmt::Write as _;
                                        let mut db = StackBuf::<16>::new();
                                        let _ = write!(
                                            db,
                                            "{:04}-{:02}-{:02}",
                                            day.year(),
                                            day.month(),
                                            day.day()
                                        );
                                        changed = value.as_str() != db.as_str();
                                        if changed {
                                            value.clear();
                                            value.push_str(db.as_str());
                                        }
                                        ui.close_menu();
                                    }
                                } else {
                                    ui.allocate_space(vec2(28.0, 28.0));
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
            if calendar.response.clicked() {
                let month_id = id.with("visible_month");
                let initial = selected.unwrap_or(today);
                if let Some(month) = initial.with_day(1) {
                    ui.data_mut(|data| {
                        data.insert_temp(month_id, month);
                        data.insert_temp(day_focus_id, initial);
                    });
                }
            }
            let input = ui.add(
                egui::TextEdit::singleline(value)
                    .hint_text("YYYY-MM-DD")
                    .desired_width(ui.available_width().clamp(32.0, 96.0)),
            );
            input
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
            changed |= input.changed();
            let invalid = !value.trim().is_empty()
                && NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").is_err();
            if invalid {
                input.on_hover_text("Enter a valid date in YYYY-MM-DD format.");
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
        .clamp(1, total - count + 1);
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
                    .on_hover_text("Previous page")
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
                    egui::WidgetType::Slider,
                    ui.is_enabled(),
                    format!("Page {current} of {total}"),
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
                response.has_focus(),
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
                    Color32::WHITE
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
                    .on_hover_text("Next page")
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
            egui::WidgetType::Slider,
            ui.is_enabled(),
            "Resize split view",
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
    if response.has_focus() {
        paint_nsm_focus_ring(painter, grip, 4.0);
    }
}

// =================================================================================================
// Complete Unified NSM UI Desktop Control Library (Honest + BoardUI + Nexus + Kokonut Parity)
// =================================================================================================

#[allow(dead_code)]
pub fn alert_banner(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    status: ControlStatus,
    title: &str,
    detail: &str,
    dismissible: bool,
) -> bool {
    let pal = design_palette();
    let accent = match status {
        ControlStatus::Idle => text_secondary(),
        ControlStatus::Loading => accent_color(),
        ControlStatus::Success => token_color(pal.success),
        ControlStatus::Error => token_color(pal.danger),
    };
    let mut dismissed = false;
    Frame::new()
        .fill(accent.gamma_multiply(if is_dark() { 0.12 } else { 0.08 }))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 8))
        .stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.35)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .size(12.5)
                            .family(semibold_family())
                            .color(text_primary()),
                    );
                    if !detail.is_empty() {
                        ui.label(RichText::new(detail).size(11.5).color(text_secondary()));
                    }
                });
                if dismissible {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_button(ui, ("alert_dismiss", id_salt), "Dismiss").clicked() {
                            dismissed = true;
                        }
                    });
                }
            });
        });
    dismissed
}

#[allow(dead_code)]
pub fn aspect_ratio<R>(
    ui: &mut Ui,
    width: f32,
    aspect_w_over_h: f32,
    add: impl FnOnce(&mut Ui, Rect) -> R,
) -> R {
    let w = width.max(24.0);
    let h = (w / aspect_w_over_h.max(0.1)).max(24.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| add(ui, rect))
        .inner
}

#[allow(dead_code)]
pub fn checkbox(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    checked: &mut bool,
    label: &str,
) -> Response {
    let pal = design_palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, mut r) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *checked, label)
        });
        if r.clicked()
            || (r.has_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)))
        {
            *checked = !*checked;
            r.mark_changed();
        }
        if ui.is_rect_visible(rect) {
            let cid = ui.id().with((&id_salt, "nsm_chk_sp"));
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
            paint_nsm_surface(p, body, 4, bg, bd, (24.0 * k) as u8, r.has_focus());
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

#[allow(dead_code)]
pub fn radio_group<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut T,
    options: &[(T, &str, &str)],
) -> bool {
    if options.is_empty() {
        return false;
    }
    let pal = design_palette();
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (i, &(opt_val, title, desc)) in options.iter().enumerate() {
                let selected = *value == opt_val;
                let resp = Frame::new()
                    .fill(if selected {
                        sidebar_active()
                    } else {
                        token_color(pal.surface_primary)
                    })
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .stroke(Stroke::new(
                        1.0_f32,
                        if selected {
                            accent_color().gamma_multiply(0.55)
                        } else {
                            token_color(pal.border_subtle)
                        },
                    ))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            ui.painter().circle_stroke(
                                dot_r.center(),
                                7.0,
                                Stroke::new(
                                    1.5_f32,
                                    if selected {
                                        accent_color()
                                    } else {
                                        token_color(pal.border_strong)
                                    },
                                ),
                            );
                            if selected {
                                ui.painter()
                                    .circle_filled(dot_r.center(), 3.8, accent_color());
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(title)
                                        .size(12.5)
                                        .family(if selected {
                                            semibold_family()
                                        } else {
                                            egui::FontFamily::Proportional
                                        })
                                        .color(text_primary()),
                                );
                                if !desc.is_empty() {
                                    ui.label(RichText::new(desc).size(11.0).color(text_muted()));
                                }
                            });
                        });
                    })
                    .response
                    .interact(Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::RadioButton,
                        ui.is_enabled(),
                        selected,
                        title,
                    )
                });
                if resp.has_focus() {
                    paint_nsm_focus_ring(ui.painter(), resp.rect, 8.0);
                    ui.input_mut(|inp| {
                        if inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            *value = options[(i + 1) % options.len()].0;
                            changed = true;
                        } else if inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            *value = options[if i == 0 { options.len() - 1 } else { i - 1 }].0;
                            changed = true;
                        }
                    });
                }
                if resp.clicked() && !selected {
                    *value = opt_val;
                    changed = true;
                }
            }
        });
    });
    changed
}

#[allow(dead_code)]
pub fn number_field(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    suffix: &str,
) -> bool {
    let (min, max) = (*range.start(), *range.end());
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled_ui(*value > min + 1e-4, |ui| {
                    button(
                        ui,
                        "dec",
                        Some(IconKind::Minus),
                        "",
                        ButtonVariant::Secondary,
                        28.0,
                    )
                    .on_hover_text("Decrease")
                })
                .inner
                .clicked()
            {
                *value = (*value - step).clamp(min, max);
                changed = true;
            }
            {
                use std::fmt::Write as _;
                let mut nb = StackBuf::<24>::new();
                if (step - step.round()).abs() < 1e-4 {
                    let _ = write!(nb, "{:.0}{suffix}", *value);
                } else {
                    let _ = write!(nb, "{:.1}{suffix}", *value);
                }
                let (vr, vresp) = ui.allocate_exact_size(vec2(64.0, 28.0), Sense::click());
                let pal = design_palette();
                paint_nsm_surface(
                    ui.painter(),
                    vr,
                    8,
                    token_color(pal.surface_secondary),
                    token_color(pal.border_subtle),
                    0,
                    vresp.has_focus(),
                );
                ui.painter().text(
                    vr.center(),
                    Align2::CENTER_CENTER,
                    nb.as_str(),
                    FontId::new(12.0, mono_family()),
                    text_primary(),
                );
                if vresp.has_focus() {
                    ui.input_mut(|inp| {
                        if inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            *value = (*value + step).clamp(min, max);
                            changed = true;
                        } else if inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            *value = (*value - step).clamp(min, max);
                            changed = true;
                        }
                    });
                }
            }
            if ui
                .add_enabled_ui(*value < max - 1e-4, |ui| {
                    button(
                        ui,
                        "inc",
                        Some(IconKind::Plus),
                        "",
                        ButtonVariant::Secondary,
                        28.0,
                    )
                    .on_hover_text("Increase")
                })
                .inner
                .clicked()
            {
                *value = (*value + step).clamp(min, max);
                changed = true;
            }
        });
    });
    changed
}

#[allow(dead_code)]
pub fn otp_field(ui: &mut Ui, id: Id, code: &mut String, digits: usize) -> bool {
    let digits = digits.clamp(4, 8);
    let pal = design_palette();
    let mut changed = false;
    let resp = ui
        .horizontal(|ui| {
            let te = ui.add(
                egui::TextEdit::singleline(code)
                    .id(id.with("otp_raw"))
                    .char_limit(digits)
                    .desired_width(digits as f32 * 36.0)
                    .font(FontId::new(16.0, mono_family()))
                    .hint_text("000000"),
            );
            changed = te.changed();
            te
        })
        .inner;
    let needs_clean = code.len() > digits
        || !code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if needs_clean {
        let mut sbuf = StackBuf::<8>::new();
        for ch in code
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(digits)
        {
            use std::fmt::Write as _;
            let _ = write!(sbuf, "{}", ch.to_ascii_uppercase());
        }
        code.clear();
        code.push_str(sbuf.as_str());
        changed = true;
    }
    let mut slots = ['\0'; 8];
    let mut filled = 0usize;
    for ch in code.chars().take(digits) {
        slots[filled] = ch;
        filled += 1;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, ch) in slots.iter().enumerate().take(digits) {
            let (sr, _) = ui.allocate_exact_size(vec2(28.0, 32.0), Sense::hover());
            let active = resp.has_focus() && i == filled.min(digits - 1);
            paint_nsm_surface(
                ui.painter(),
                sr,
                8,
                token_color(pal.surface_secondary),
                if active {
                    accent_color()
                } else {
                    token_color(pal.border_subtle)
                },
                if active { 18 } else { 0 },
                active,
            );
            if i < filled {
                let mut cb = [0u8; 4];
                ui.painter().text(
                    sr.center(),
                    Align2::CENTER_CENTER,
                    ch.encode_utf8(&mut cb),
                    FontId::new(14.0, mono_family()),
                    text_primary(),
                );
            }
        }
    });
    changed
}

#[allow(dead_code)]
pub fn time_field(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    hour: &mut u8,
    minute: &mut u8,
) -> bool {
    let (mut h_f, mut m_f) = (f32::from(*hour), f32::from(*minute));
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if number_field(ui, "hr", &mut h_f, 0.0..=23.0, 1.0, "h") {
                *hour = (h_f.round() as u8).min(23);
                changed = true;
            }
            ui.label(
                RichText::new(":")
                    .size(13.0)
                    .family(mono_family())
                    .color(text_muted()),
            );
            if number_field(ui, "min", &mut m_f, 0.0..=55.0, 5.0, "m") {
                *minute = (m_f.round() as u8).min(59);
                changed = true;
            }
        });
    });
    changed
}

#[allow(dead_code)]
pub fn input_group(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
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
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_icon(ui.painter(), ir, prefix, text_muted());
                let mut resp = ui.add(
                    egui::TextEdit::singleline(value)
                        .frame(false)
                        .hint_text(hint)
                        .desired_width((width - 48.0).max(80.0)),
                );
                if !value.is_empty() && close_button(ui, ("in_clr", id_salt), "Clear").clicked() {
                    value.clear();
                    resp.mark_changed();
                }
                resp
            })
            .inner
        })
        .inner
}

#[allow(dead_code)]
pub fn autocomplete(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut String,
    suggestions: &[&str],
    hint: &str,
) -> bool {
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        let resp = input_group(
            ui,
            "ac_in",
            IconKind::Search,
            value,
            hint,
            ui.available_width().min(280.0),
        );
        changed |= resp.changed();
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            let mut nbuf = StackBuf::<64>::new();
            for ch in trimmed.chars() {
                use std::fmt::Write as _;
                let _ = write!(nbuf, "{}", ch.to_ascii_lowercase());
            }
            let needle = nbuf.as_str();
            let mut matches: smallvec::SmallVec<[&str; 5]> = smallvec::SmallVec::new();
            for &s in suggestions {
                if matches.len() >= 5 {
                    break;
                }
                if contains_ascii_ci(s, needle) && !s.eq_ignore_ascii_case(trimmed) {
                    matches.push(s);
                }
            }
            if !matches.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (i, m) in matches.iter().enumerate() {
                        if button(ui, ("ac_pick", i), None, m, ButtonVariant::Secondary, 24.0)
                            .clicked()
                        {
                            *value = (*m).to_owned();
                            changed = true;
                        }
                    }
                });
            }
        }
    });
    changed
}

#[allow(dead_code)]
pub fn token_input(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    tags: &mut Vec<String>,
    draft: &mut String,
    hint: &str,
) -> bool {
    let mut changed = false;
    let pal = design_palette();
    ui.push_id(id_salt, |ui| {
        Frame::new()
            .fill(token_color(pal.surface_secondary))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 4))
            .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
            .show(ui, |ui| {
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
                                            .color(accent_color()),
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
                        egui::TextEdit::singleline(draft)
                            .frame(false)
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

#[allow(dead_code)]
pub fn fieldset<R>(
    ui: &mut Ui,
    legend: &str,
    description: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    card(ui, Some(legend), description, add)
}

#[allow(dead_code)]
pub fn density_picker(ui: &mut Ui, id_salt: impl std::hash::Hash, ui_scale: &mut f32) -> bool {
    let mut tier: u8 = if *ui_scale <= 0.94 {
        0
    } else if *ui_scale >= 1.08 {
        2
    } else {
        1
    };
    if button_group(
        ui,
        id_salt,
        &mut tier,
        &[(0u8, "Compact"), (1, "Default"), (2, "Spacious")],
    ) {
        *ui_scale = match tier {
            0 => 0.90,
            2 => 1.12,
            _ => 1.00,
        };
        true
    } else {
        false
    }
}
