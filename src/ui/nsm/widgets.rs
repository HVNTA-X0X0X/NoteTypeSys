//! NSM UI status displays, progress gauges, docks, breadcrumbs, tabs, and interactive controls.

use super::ButtonVariant;
use super::StackBuf;
use super::button;
use super::empty_state;
use super::frame_dt;
use super::motion_pref;
use super::paint_nsm_surface;
use crate::perf::RepaintTier;
use crate::perf::request_repaint_tier;
use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::kokonut;
use crate::ui::motion as ui_motion;
use crate::ui::theme::accent_color;
use crate::ui::theme::border_subtle;
use crate::ui::theme::card_fill;
use crate::ui::theme::design_palette;
use crate::ui::theme::is_dark;
use crate::ui::theme::mono_family;
use crate::ui::theme::semibold_family;
use crate::ui::theme::text_muted;
use crate::ui::theme::text_primary;
use crate::ui::theme::text_secondary;
use crate::ui::theme::token_color;
use crate::ui::theme::top_highlight;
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
use notesys_design_system::kokonut::DynamicTextMode;
use notesys_design_system::motion::MotionPreference;
use notesys_design_system::motion::SpringSpec;
use notesys_design_system::motion::SpringState;
use notesys_design_system::nsm::ButtonSize;
use notesys_design_system::nsm::ChecklistRingState;
use notesys_design_system::nsm::ControlStatus;
use notesys_design_system::nsm::LiquidGaugeState;
use notesys_design_system::nsm::MagnifyDockState;
use notesys_design_system::nsm::OdometerClockState;
use notesys_design_system::nsm::RollingNumberState;
use notesys_design_system::nsm::SloshSliderState;

/// BoardUI multi-segment Stage Bar (storage / task completion / focus split).
pub fn stage_bar(ui: &mut Ui, segments: &[(f32, Color32)], height: f32) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height.max(6.0)), Sense::hover());
    let p = ui.painter();
    let r = (rect.height() * 0.5).min(4.0);
    p.rect_filled(rect, r, border_subtle());
    let total: f32 = segments
        .iter()
        .map(|(v, _)| v.max(0.0))
        .sum::<f32>()
        .max(1e-5);
    let mut x = rect.left();
    for (i, (val, col)) in segments.iter().enumerate() {
        let w = (val.max(0.0) / total) * rect.width();
        if w <= 0.5 {
            continue;
        }
        let gap = if i + 1 < segments.len() && w > 4.0 {
            2.0
        } else {
            0.0
        };
        let seg_r =
            Rect::from_min_size(pos2(x, rect.top()), vec2((w - gap).max(1.0), rect.height()));
        p.rect_filled(seg_r, r, *col);
        x += w;
    }
}

/// BoardUI + Nexus UI rolling KPI Stat Card with tabular monospace figure and delta badge.
pub fn stat_card(
    ui: &mut Ui,
    id: Id,
    title: &str,
    target_value: f32,
    suffix: &str,
    delta_label: Option<&str>,
    progress: Option<f32>,
) {
    let pal = design_palette();
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let mut state = ui.ctx().data_mut(|d| {
        d.get_temp::<RollingNumberState>(id)
            .unwrap_or_else(|| RollingNumberState::new(target_value))
    });
    if state.step(target_value, dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    let resp = Frame::new()
        .fill(card_fill())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(11.5).color(text_muted()));
                if let Some(delta) = delta_label {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let col = if delta.starts_with('-') {
                            token_color(pal.danger)
                        } else {
                            token_color(pal.success)
                        };
                        crate::ui::widgets::status_pill(ui, delta, col);
                    });
                }
            });
            ui.add_space(4.0);
            {
                use std::fmt::Write as _;
                let mut vbuf = StackBuf::<48>::new();
                let _ = write!(vbuf, "{}{}", state.display_i64(), suffix);
                ui.label(
                    RichText::new(vbuf.as_str())
                        .font(FontId::new(22.0, mono_family()))
                        .color(text_primary()),
                );
            }
            if let Some(p_val) = progress {
                ui.add_space(8.0);
                let cl = p_val.clamp(0.0, 1.0);
                stage_bar(
                    ui,
                    &[(cl, accent_color()), ((1.0 - cl).max(0.0), border_subtle())],
                    6.0,
                );
            }
        });
    if is_dark() {
        top_highlight(ui.painter(), resp.response.rect, 12.0, 18);
    }
}

/// Nexus UI dual-wave Liquid Gauge pill (storage / indexing / export progress).
#[allow(dead_code)]
pub fn liquid_progress(ui: &mut Ui, id: Id, label: &str, fraction: f32) {
    let pal = design_palette();
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 32.0), Sense::hover());

    let pointer_tilt = resp
        .hover_pos()
        .map(|p| ((p.x - rect.center().x) / (rect.width() * 0.5).max(1.0)).clamp(-1.0, 1.0))
        .unwrap_or(0.0);

    let mut state = ui.ctx().data_mut(|d| {
        d.get_temp::<LiquidGaugeState>(id)
            .unwrap_or_else(|| LiquidGaugeState::new(fraction))
    });
    if state.step(fraction, pointer_tilt, dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    let fill_frac = state.level.value.clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(12),
        token_color(pal.surface_secondary),
        Stroke::new(1.0_f32, token_color(pal.border_subtle)),
        egui::StrokeKind::Inside,
    );

    let fill_w = (rect.width() - 4.0) * fill_frac;
    if fill_w > 2.0 {
        let wave_h = state.wave_offset_px(0.5, 1.5);
        let fill_r = Rect::from_min_size(
            pos2(
                rect.left() + 2.0,
                (rect.top() + 2.0 + wave_h * 0.25).clamp(rect.top() + 2.0, rect.bottom() - 4.0),
            ),
            vec2(fill_w, (rect.height() - 4.0).max(4.0)),
        );
        p.rect_filled(
            fill_r,
            CornerRadius::same(8),
            accent_color().gamma_multiply(0.32),
        );
    }

    let pct = (fill_frac * 100.0).round() as u32;
    p.text(
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        text_primary(),
    );
    {
        use std::fmt::Write as _;
        let mut pbuf = StackBuf::<8>::new();
        let _ = write!(pbuf, "{pct}%");
        p.text(
            pos2(rect.right() - 12.0, rect.center().y),
            Align2::RIGHT_CENTER,
            pbuf.as_str(),
            FontId::new(11.5, mono_family()),
            accent_color(),
        );
    }
}

/// Nexus UI proximity-magnified floating dock (`Magnify Dock` / `Glow Dock`).
/// Returns the clicked item index, if any.
#[allow(dead_code)]
pub fn tool_dock<const N: usize>(
    ui: &mut Ui,
    id: Id,
    items: &[(IconKind, &str, bool); N],
) -> Option<usize> {
    let pal = design_palette();
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let base_slot = 36.0_f32;
    let gap = 6.0_f32;
    let pad = 8.0_f32;
    let dock_w = pad * 2.0 + N as f32 * base_slot + (N.saturating_sub(1)) as f32 * gap;
    let (dock_rect, _) = ui.allocate_exact_size(vec2(dock_w, 48.0), Sense::hover());

    let mut centers = [0.0_f32; N];
    for (i, c) in centers.iter_mut().enumerate() {
        *c = dock_rect.left() + pad + base_slot * 0.5 + i as f32 * (base_slot + gap);
    }

    let pointer_x = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|pos| dock_rect.expand2(vec2(24.0, 20.0)).contains(*pos))
        .map(|pos| pos.x);

    let mut state = ui.ctx().data_mut(|d| {
        d.get_temp::<MagnifyDockState<N>>(id)
            .unwrap_or_else(|| MagnifyDockState::new(1.28, 92.0))
    });
    if state.step(&centers, pointer_x, dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    let p = ui.painter();
    p.rect(
        dock_rect,
        CornerRadius::same(16),
        token_color(pal.surface_elevated),
        Stroke::new(1.0_f32, token_color(pal.border_strong)),
        egui::StrokeKind::Inside,
    );
    if is_dark() {
        top_highlight(p, dock_rect, 16.0, 26);
    }

    let mut clicked = None;
    for (i, (icon, tip, active)) in items.iter().enumerate() {
        let sc = state.scales[i].value;
        let sz = base_slot * sc;
        let lift = (sc - 1.0) * 18.0;
        let center = pos2(centers[i], dock_rect.center().y - lift);
        let item_rect = Rect::from_center_size(center, Vec2::splat(sz));
        let resp = ui.interact(item_rect, id.with(("dock_item", i)), Sense::click());
        let fill = if *active {
            accent_color().gamma_multiply(0.22)
        } else if resp.hovered() {
            token_color(pal.surface_secondary)
        } else {
            Color32::TRANSPARENT
        };
        let bd = if *active {
            accent_color().gamma_multiply(0.50)
        } else if resp.hovered() {
            token_color(pal.border_subtle)
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            p.rect(
                item_rect,
                CornerRadius::same(12),
                fill,
                Stroke::new(1.0_f32, bd),
                egui::StrokeKind::Inside,
            );
        }
        let icon_fg = if *active {
            accent_color()
        } else {
            text_primary()
        };
        paint_icon(
            p,
            Rect::from_center_size(center, Vec2::splat(18.0 * sc)),
            *icon,
            icon_fg,
        );
        if *active {
            p.circle_filled(
                pos2(centers[i], dock_rect.bottom() - 4.0),
                2.0,
                accent_color(),
            );
        }
        if resp.on_hover_text(*tip).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Nexus UI Slosh / Wake Slider with spring-lagged fill and tactile thumb expansion.
#[allow(dead_code)]
pub fn slosh_slider_demo(
    ui: &mut Ui,
    id: Id,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let pal = design_palette();
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);

    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().max(120.0), 28.0),
        Sense::click_and_drag(),
    );
    let mut changed = false;
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let pad = 10.0;
        let t =
            ((pos.x - (rect.left() + pad)) / (rect.width() - pad * 2.0).max(1.0)).clamp(0.0, 1.0);
        let next = min + t * span;
        if (next - *value).abs() > 1e-5 {
            *value = next;
            changed = true;
        }
    }
    let norm = ((*value - min) / span).clamp(0.0, 1.0);
    let mut st = ui.ctx().data_mut(|d| {
        d.get_temp::<SloshSliderState>(id)
            .unwrap_or_else(|| SloshSliderState::new(norm))
    });
    if st.step(norm, resp.dragged(), resp.hovered(), dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let pad = 10.0;
        let track_y = rect.center().y;
        let track_l = rect.left() + pad;
        let track_r = rect.right() - pad;
        let track_w = (track_r - track_l).max(1.0);
        let track_rect =
            Rect::from_min_max(pos2(track_l, track_y - 3.0), pos2(track_r, track_y + 3.0));
        p.rect(
            track_rect,
            CornerRadius::same(4),
            token_color(pal.surface_secondary),
            Stroke::new(1.0_f32, token_color(pal.border_subtle)),
            egui::StrokeKind::Inside,
        );
        let fill_x = track_l + track_w * st.value.value.clamp(0.0, 1.0);
        let wake_h = (3.0 + st.wake_tilt.value.abs() * 1.6).min(5.0);
        let fill_rect = Rect::from_min_max(
            pos2(track_l, track_y - wake_h),
            pos2(fill_x.max(track_l + 4.0), track_y + wake_h),
        );
        p.rect_filled(fill_rect, CornerRadius::same(4), accent_color());

        let thumb_r = 7.5 * st.thumb_scale.value;
        let thumb_c = pos2(fill_x, track_y);
        p.circle_filled(thumb_c, thumb_r, Color32::WHITE);
        p.circle_stroke(
            thumb_c,
            thumb_r,
            Stroke::new(1.2_f32, accent_color().gamma_multiply(0.85)),
        );
    }
    changed
}

/// Honest UI explicit status indicator badge (never fabricates loading or optimistic state).
#[allow(dead_code)]
pub fn status_badge(ui: &mut Ui, status: ControlStatus, label: &str) {
    let pal = design_palette();
    let col = match status {
        ControlStatus::Idle => text_secondary(),
        ControlStatus::Loading => accent_color(),
        ControlStatus::Success => token_color(pal.success),
        ControlStatus::Error => token_color(pal.danger),
    };
    let reduced = motion_pref(ui) != MotionPreference::Full;
    let pulse = if status == ControlStatus::Loading && !reduced {
        request_repaint_tier(RepaintTier::ClockOrSpinner);
        let t = ui.ctx().input(|i| i.time) as f32;
        0.55 + 0.45 * (t * 4.2).sin().abs()
    } else {
        1.0
    };
    Frame::new()
        .fill(col.gamma_multiply(if is_dark() { 0.14 } else { 0.10 }))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 2))
        .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.32)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                if status == ControlStatus::Loading && !reduced {
                    ui.painter().circle_filled(
                        dot_r.center(),
                        4.2,
                        col.gamma_multiply(0.24 * pulse),
                    );
                }
                ui.painter()
                    .circle_filled(dot_r.center(), 3.0, col.gamma_multiply(pulse));
                ui.label(
                    RichText::new(label)
                        .size(11.5)
                        .family(mono_family())
                        .color(col),
                );
            });
        });
}

/// BoardUI interactive Breadcrumb trail. Returns clicked crumb index, if any.
#[allow(dead_code)]
pub fn breadcrumb(ui: &mut Ui, segments: &[&str]) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let last = segments.len().saturating_sub(1);
        for (i, seg) in segments.iter().enumerate() {
            let is_last = i == last;
            let text_col = if is_last {
                text_primary()
            } else {
                text_muted()
            };
            let resp = ui.add(
                egui::Label::new(
                    RichText::new(*seg)
                        .size(12.5)
                        .family(if is_last {
                            semibold_family()
                        } else {
                            egui::FontFamily::Proportional
                        })
                        .color(text_col),
                )
                .sense(if is_last {
                    Sense::hover()
                } else {
                    Sense::click()
                }),
            );
            if !is_last && resp.clicked() {
                clicked = Some(i);
            }
            if !is_last {
                let (cr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                paint_icon(ui.painter(), cr, IconKind::ChevronRight, text_muted());
            }
        }
    });
    clicked
}

/// BoardUI "Close Button — the little ×, done properly": tactile 28×28 vector close trigger.
pub fn close_button(ui: &mut Ui, id_salt: impl std::hash::Hash, tip: &str) -> Response {
    button(
        ui,
        id_salt,
        Some(IconKind::Close),
        "",
        ButtonVariant::Ghost,
        ButtonSize::Sm.height_px(),
    )
    .on_hover_text(tip)
}

/// BoardUI square icon-only button (`Icon Button`) with 1 px hairline and tactile press.
#[allow(dead_code)]
pub fn icon_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    icon: IconKind,
    active: bool,
    size: ButtonSize,
    tip: &str,
) -> Response {
    let variant = if active {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };
    button(ui, id_salt, Some(icon), "", variant, size.height_px()).on_hover_text(tip)
}

/// BoardUI single or centered-label content divider (`Divider`).
pub fn divider(ui: &mut Ui, label: Option<&str>) {
    let h = if label.is_some() { 18.0 } else { 8.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let y = rect.center().y;
    let p = ui.painter();
    let stroke = Stroke::new(1.0_f32, border_subtle());
    if let Some(txt) = label.filter(|s| !s.is_empty()) {
        let font = FontId::proportional(11.0);
        let tw = p
            .layout_no_wrap(txt.to_owned(), font.clone(), text_muted())
            .size()
            .x;
        let gap = tw * 0.5 + 10.0;
        let cx = rect.center().x;
        if cx - gap > rect.left() {
            p.line_segment([pos2(rect.left(), y), pos2(cx - gap, y)], stroke);
        }
        if cx + gap < rect.right() {
            p.line_segment([pos2(cx + gap, y), pos2(rect.right(), y)], stroke);
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            txt,
            font,
            text_muted(),
        );
    } else {
        p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
    }
}

/// BoardUI / Honest UI Meter with explicit threshold color (neutral -> warning -> danger).
#[allow(dead_code)]
pub fn meter(ui: &mut Ui, label: &str, value_label: &str, fraction: f32) {
    let pal = design_palette();
    let f = fraction.clamp(0.0, 1.0);
    let fill_col = if f >= 0.90 {
        token_color(pal.danger)
    } else if f >= 0.75 {
        token_color(pal.warning)
    } else {
        accent_color()
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.0).color(text_secondary()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(value_label)
                        .size(11.5)
                        .family(mono_family())
                        .color(text_primary()),
                );
            });
        });
        stage_bar(
            ui,
            &[(f, fill_col), ((1.0 - f).max(0.0), border_subtle())],
            6.0,
        );
    });
}

/// Honest UI explicit Task Row (Completed / Running / Failed with retry / Queued).
#[allow(dead_code)]
pub fn task_row(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    title: &str,
    status: ControlStatus,
    detail: Option<&str>,
) -> bool {
    let pal = design_palette();
    let mut retry_clicked = false;
    let (dot_col, status_txt) = match status {
        ControlStatus::Idle => (text_muted(), "Queued"),
        ControlStatus::Loading => (accent_color(), "Running"),
        ControlStatus::Success => (token_color(pal.success), "Done"),
        ControlStatus::Error => (token_color(pal.danger), "Failed"),
    };
    Frame::new()
        .fill(token_color(pal.surface_primary))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(dr.center(), 3.5, dot_col);
                ui.label(RichText::new(title).size(13.0).color(text_primary()));
                if let Some(d) = detail {
                    ui.label(RichText::new(d).size(11.5).color(text_muted()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if status == ControlStatus::Error
                        && button(
                            ui,
                            ("retry", id_salt),
                            None,
                            "Try again",
                            ButtonVariant::Secondary,
                            24.0,
                        )
                        .clicked()
                    {
                        retry_clicked = true;
                    }
                    ui.label(
                        RichText::new(status_txt)
                            .size(11.0)
                            .family(mono_family())
                            .color(dot_col),
                    );
                });
            });
        });
    retry_clicked
}

/// BoardUI Dropzone (`Drag and drop to upload or select`) with hover/active accent hairline.
#[allow(dead_code)]
pub fn dropzone(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    headline: &str,
    hint: &str,
    dragging_over: bool,
) -> Response {
    let pal = design_palette();
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width().max(180.0), 88.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let active = dragging_over || resp.hovered();
        let dz_id = ui.id().with(id_salt);
        let glow = ui_motion::hover_fade(ui.ctx(), dz_id.with("glow"), active);
        let sc = ui_motion::press_scale(
            ui.ctx(),
            dz_id.with("prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        let base_bg = token_color(pal.surface_secondary)
            .lerp_to_gamma(token_color(pal.surface_elevated), glow);
        let bg = if dragging_over {
            base_bg.lerp_to_gamma(accent_color(), 0.14)
        } else {
            base_bg
        };
        let bd = token_color(pal.border_strong).lerp_to_gamma(
            accent_color(),
            if dragging_over { 0.85 } else { 0.45 * glow },
        );
        let p = ui.painter();
        paint_nsm_surface(
            p,
            body,
            12,
            bg,
            bd,
            (14.0 + 14.0 * glow) as u8,
            resp.has_focus(),
        );
        let ir =
            Rect::from_center_size(pos2(body.center().x, body.top() + 26.0), Vec2::splat(20.0));
        paint_icon(
            p,
            ir,
            IconKind::Import,
            text_secondary().lerp_to_gamma(accent_color(), glow),
        );
        p.text(
            pos2(body.center().x, body.top() + 50.0),
            Align2::CENTER_CENTER,
            headline,
            FontId::new(13.0, semibold_family()),
            text_primary(),
        );
        p.text(
            pos2(body.center().x, body.top() + 68.0),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(11.5),
            text_muted(),
        );
    }
    resp
}

/// Nexus UI Animated Odometer Countdown (`MM:SS` or `HH:MM:SS` with spring digit roll).
#[allow(dead_code)]
pub fn odometer(ui: &mut Ui, id: Id, total_secs: u64, show_hours: bool, font_size: f32) {
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let mut state = ui.ctx().data_mut(|d| {
        d.get_temp::<OdometerClockState>(id)
            .unwrap_or_else(|| OdometerClockState::new(total_secs))
    });
    if state.step(total_secs, dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    let pal = design_palette();
    let start = if show_hours { 0 } else { 2 };
    let font = FontId::new(font_size, mono_family());
    let cell_w = (font_size * 0.72).max(14.0);
    let cell_h = (font_size * 1.35).max(24.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, digit) in state.digits.iter().enumerate().skip(start) {
            if i > start && i % 2 == 0 {
                ui.label(RichText::new(":").font(font.clone()).color(text_muted()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(cell_w, cell_h), Sense::hover());
            let p = ui.painter();
            p.rect(
                rect,
                CornerRadius::same(4),
                token_color(pal.surface_secondary),
                Stroke::new(1.0_f32, token_color(pal.border_subtle)),
                egui::StrokeKind::Inside,
            );
            let v = digit.value.clamp(0.0, 9.0);
            let d_lo = v.floor() as u8;
            let frac = v - v.floor();
            let clip = p.with_clip_rect(rect);
            let mut buf = [b'0' + d_lo];
            let s_lo = std::str::from_utf8(&buf).unwrap_or("0");
            clip.text(
                pos2(rect.center().x, rect.center().y - frac * cell_h),
                Align2::CENTER_CENTER,
                s_lo,
                font.clone(),
                text_primary(),
            );
            if frac > 0.02 {
                buf[0] = b'0' + ((d_lo + 1) % 10);
                let s_hi = std::str::from_utf8(&buf).unwrap_or("0");
                clip.text(
                    pos2(rect.center().x, rect.center().y + (1.0 - frac) * cell_h),
                    Align2::CENTER_CENTER,
                    s_hi,
                    font.clone(),
                    text_primary(),
                );
            }
        }
    });
}

/// Kokonut UI Onboarding Checklist header with spring progress ring.
#[allow(dead_code)]
pub fn checklist_ring(ui: &mut Ui, id: Id, title: &str, done: usize, total: usize) {
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let init = if total == 0 {
        1.0
    } else {
        done.min(total) as f32 / total as f32
    };
    let mut state = ui.ctx().data_mut(|d| {
        d.get_temp::<ChecklistRingState>(id)
            .unwrap_or_else(|| ChecklistRingState::new(init))
    });
    if state.step(done, total, dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        crate::ui::widgets::progress_ring(
            ui,
            state.progress.value.clamp(0.0, 1.0),
            22.0,
            accent_color(),
        );
        ui.label(
            RichText::new(title)
                .size(13.5)
                .family(semibold_family())
                .color(text_primary()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            use std::fmt::Write as _;
            let mut rbuf = StackBuf::<32>::new();
            let _ = write!(rbuf, "{done}/{total}");
            ui.label(
                RichText::new(rbuf.as_str())
                    .size(11.5)
                    .family(mono_family())
                    .color(text_muted()),
            );
        });
    });
}

/// Kokonut UI floating Unsaved Changes bar (`N unsaved changes · Revert · Save changes`).
/// Returns `Some(true)` on Save, `Some(false)` on Revert.
#[allow(dead_code)]
pub fn unsaved_bar(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    edited_count: usize,
) -> Option<bool> {
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let sp_id = ui.id().with((&id_salt, "nsm_unsaved_reveal"));
    let mut reveal = ui.ctx().data_mut(|d| {
        d.get_temp::<SpringState>(sp_id)
            .unwrap_or_else(|| SpringState::at(if edited_count > 0 { 1.0 } else { 0.0 }))
    });
    if reveal.step(
        if edited_count > 0 { 1.0 } else { 0.0 },
        SpringSpec::QUICK,
        dt,
        pref,
    ) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(sp_id, reveal));
    let vis = reveal.value.clamp(0.0, 1.0);
    if edited_count == 0 && vis < 0.02 {
        return None;
    }

    let pal = design_palette();
    let mut action = None;
    ui.scope(|ui| {
        ui.set_opacity(vis);
        let resp = Frame::new()
            .fill(token_color(pal.surface_elevated))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(12, 8))
            .stroke(Stroke::new(1.0_f32, token_color(pal.border_strong)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    use std::fmt::Write as _;
                    let mut ubuf = StackBuf::<40>::new();
                    let label = if edited_count == 1 {
                        "1 unsaved change"
                    } else {
                        let _ = write!(ubuf, "{edited_count} unsaved changes");
                        ubuf.as_str()
                    };
                    status_badge(ui, ControlStatus::Idle, label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(
                            ui,
                            (&id_salt, "save"),
                            None,
                            "Save changes",
                            ButtonVariant::Primary,
                            28.0,
                        )
                        .clicked()
                        {
                            action = Some(true);
                        }
                        if button(
                            ui,
                            (&id_salt, "revert"),
                            None,
                            "Revert",
                            ButtonVariant::Ghost,
                            28.0,
                        )
                        .clicked()
                        {
                            action = Some(false);
                        }
                    });
                });
            });
        if is_dark() {
            top_highlight(ui.painter(), resp.response.rect, 12.0, (24.0 * vis) as u8);
        }
    });
    action
}

/// BoardUI Command Palette keyboard shortcut legend footer (`↑↓ Navigate · ↵ Run · Esc Close`).
pub fn command_palette_footer(ui: &mut Ui, result_count: usize) {
    ui.add_space(4.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(
        egui::Rangef::new(r.left(), r.right()),
        ui.cursor().top(),
        Stroke::new(1.0_f32, border_subtle()),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        keycap(ui, "↑↓");
        ui.label(RichText::new("Navigate").size(11.0).color(text_muted()));
        ui.add_space(4.0);
        keycap(ui, "↵");
        ui.label(RichText::new("Run").size(11.0).color(text_muted()));
        ui.add_space(4.0);
        keycap(ui, "ESC");
        ui.label(RichText::new("Close").size(11.0).color(text_muted()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            use std::fmt::Write as _;
            let mut ibuf = StackBuf::<24>::new();
            let _ = write!(ibuf, "{result_count} items");
            ui.label(
                RichText::new(ibuf.as_str())
                    .size(10.5)
                    .family(mono_family())
                    .color(text_muted()),
            );
        });
    });
}

/// Unified spring-driven sliding pill tabs (swipe + click + keyboard Left/Right + specular catchlight).
#[inline]
pub fn tabs(ui: &mut Ui, id: Id, selected: &mut usize, labels: &[&str]) -> bool {
    kokonut::smooth_tab(ui, id, selected, labels)
}

pub fn tabs_compact(
    ui: &mut Ui,
    id: Id,
    selected: &mut usize,
    labels: &[&str],
    max_width: f32,
) -> bool {
    kokonut::smooth_tab_compact(ui, id, selected, labels, max_width)
}

/// Unified press-and-hold confirmation button for destructive actions.
#[inline]
pub fn hold_button(ui: &mut Ui, id: Id, label: &str, fill_color: Color32) -> bool {
    kokonut::hold_button(ui, id, label, fill_color)
}

/// Unified rounded shortcut keycap (`[Ctrl+K]`, `[ESC]`, `[↵]`).
#[inline]
pub fn keycap(ui: &mut Ui, text: &str) {
    kokonut::keycap_badge(ui, text);
}

/// Unified dynamic text transition readout (morph / decode, zero-allocation steady state).
#[inline]
pub fn dynamic_text(
    ui: &mut Ui,
    id: Id,
    text: &str,
    mode: DynamicTextMode,
    font_size: f32,
    color: Color32,
) {
    kokonut::dynamic_text(ui, id, text, mode, font_size, color);
}

/// Unified truthful background activity ticker (`Syncing...`, `Indexing...`) — zero AI branding.
#[inline]
pub fn status_ticker(ui: &mut Ui, id: Id, messages: &[&'static str], show_elapsed: bool) {
    kokonut::ai_text_loading(ui, id, messages, show_elapsed);
}

/// Unified concentric multi-ring activity gauge.
#[inline]
pub fn activity_ring(ui: &mut Ui, id: Id, targets: [f32; 3], diameter: f32) {
    kokonut::apple_activity_ring(ui, id, targets, diameter);
}

/// Unified interactive spread page-flip reading viewer.
#[inline]
pub fn page_flip(ui: &mut Ui, id: Id, pages: &[&str], current_spread: &mut usize) {
    kokonut::page_flip_book(ui, id, pages, current_spread);
}

/// Unified shared refractive Liquid Slider (keyboard arrows/Home/End + logarithmic + step support).
#[allow(dead_code)]
#[inline]
pub fn slider<'a, T: egui::emath::Numeric>(
    value: &'a mut T,
    range: std::ops::RangeInclusive<T>,
) -> crate::ui::widgets::LiquidSlider<'a, T> {
    crate::ui::widgets::LiquidSlider::new(value, range)
}

/// Unified shared Liquid Switch for immediate-effect settings.
#[allow(dead_code)]
#[inline]
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    crate::ui::widgets::switch(ui, on)
}

#[allow(dead_code)]
pub fn skeleton(ui: &mut Ui, size: Vec2, radius: u8) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let reduced = motion_pref(ui) != MotionPreference::Full;
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same(radius),
        border_subtle().gamma_multiply(0.45),
    );
    if !reduced {
        request_repaint_tier(RepaintTier::ClockOrSpinner);
        let t = (ui.ctx().input(|i| i.time) as f32 * 0.9).fract();
        let band_w = (rect.width() * 0.35).max(20.0);
        let bx = rect.left() - band_w + (rect.width() + band_w * 2.0) * t;
        let band =
            Rect::from_min_size(pos2(bx, rect.top()), vec2(band_w, rect.height())).intersect(rect);
        if band.is_positive() {
            p.rect_filled(
                band,
                CornerRadius::same(radius),
                Color32::from_white_alpha(if is_dark() { 14 } else { 32 }),
            );
        }
    }
}

#[allow(dead_code)]
pub fn spinner(ui: &mut Ui, diameter: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter.max(12.0)), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let reduced = motion_pref(ui) != MotionPreference::Full;
    let p = ui.painter();
    let c = rect.center();
    let rad = (diameter * 0.38).max(4.0);
    p.circle_stroke(c, rad, Stroke::new(2.0_f32, border_subtle()));
    let start = if reduced {
        -core::f32::consts::FRAC_PI_2
    } else {
        request_repaint_tier(RepaintTier::ClockOrSpinner);
        ui.ctx().input(|i| i.time) as f32 * 5.0
    };
    let stroke = Stroke::new(2.0_f32, accent_color());
    let mut prev = pos2(c.x + start.cos() * rad, c.y + start.sin() * rad);
    for k in 1..=14 {
        let a = start + core::f32::consts::PI * 1.1 * (k as f32 / 14.0);
        let cur = pos2(c.x + a.cos() * rad, c.y + a.sin() * rad);
        p.line_segment([prev, cur], stroke);
        prev = cur;
    }
}

#[allow(dead_code)]
pub fn carousel(
    ui: &mut Ui,
    id: Id,
    count: usize,
    item_w: f32,
    render_item: impl Fn(&mut Ui, usize),
) {
    if count == 0 {
        return;
    }
    let off_id = id.with("carousel_idx");
    let mut start = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(off_id))
        .unwrap_or(0)
        .min(count - 1);
    let visible = ((ui.available_width() / (item_w + 8.0)).floor() as usize).clamp(1, count);
    ui.horizontal(|ui| {
        if ui
            .add_enabled_ui(start > 0, |ui| {
                button(
                    ui,
                    (id, "c_prev"),
                    Some(IconKind::ChevronLeft),
                    "",
                    ButtonVariant::Ghost,
                    28.0,
                )
            })
            .inner
            .clicked()
        {
            start = start.saturating_sub(1);
        }
        for i in start..(start + visible).min(count) {
            ui.allocate_ui_with_layout(
                vec2(item_w, 112.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    render_item(ui, i);
                },
            );
        }
        if ui
            .add_enabled_ui(start + visible < count, |ui| {
                button(
                    ui,
                    (id, "c_next"),
                    Some(IconKind::ChevronRight),
                    "",
                    ButtonVariant::Ghost,
                    28.0,
                )
            })
            .inner
            .clicked()
        {
            start = (start + 1).min(count.saturating_sub(visible));
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(off_id, start));
}

#[allow(dead_code)]
pub fn tree_view(
    ui: &mut Ui,
    id: Id,
    items: &[(usize, &str, bool)],
    selected: Option<usize>,
) -> Option<usize> {
    let mut clicked = None;
    ui.push_id(id, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (idx, &(depth, label, is_folder)) in items.iter().enumerate() {
                ui.horizontal(|ui| {
                    if depth > 0 {
                        ui.add_space(depth as f32 * 14.0);
                    }
                    if button(
                        ui,
                        ("tv", idx),
                        Some(if is_folder {
                            IconKind::Folder
                        } else {
                            IconKind::Page
                        }),
                        label,
                        if selected == Some(idx) {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        },
                        26.0,
                    )
                    .clicked()
                    {
                        clicked = Some(idx);
                    }
                });
            }
        });
    });
    clicked
}

#[allow(dead_code)]
pub fn link_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    icon: Option<IconKind>,
    label: &str,
) -> Response {
    button(
        ui,
        ("lnk", id_salt),
        icon,
        label,
        ButtonVariant::Ghost,
        26.0,
    )
}

#[allow(dead_code)]
pub fn avatar_group(ui: &mut Ui, initials: &[char], radius: f32) {
    if initials.is_empty() {
        return;
    }
    let shown = initials.len().min(5);
    let step = radius * 1.45;
    let (rect, _) = ui.allocate_exact_size(
        vec2(
            radius * 2.0 + (shown.saturating_sub(1) as f32) * step,
            radius * 2.0,
        ),
        Sense::hover(),
    );
    let p = ui.painter();
    let pal = design_palette();
    for (i, &ch) in initials.iter().take(shown).enumerate() {
        let c = pos2(rect.left() + radius + i as f32 * step, rect.center().y);
        let fill = match i % 3 {
            0 => accent_color(),
            1 => token_color(pal.success),
            _ => token_color(pal.surface_elevated),
        };
        p.circle_filled(c, radius, fill);
        p.circle_stroke(
            c,
            radius,
            Stroke::new(1.5_f32, token_color(pal.surface_primary)),
        );
        let mut buf = [0u8; 4];
        p.text(
            c,
            Align2::CENTER_CENTER,
            ch.encode_utf8(&mut buf),
            FontId::new(radius * 0.9, semibold_family()),
            Color32::WHITE,
        );
    }
}

#[allow(dead_code)]
pub fn copy_button(ui: &mut Ui, id: Id, text: &str, label: &str) -> bool {
    let now = ui.ctx().input(|i| i.time);
    let copied = now < ui.ctx().data(|d| d.get_temp::<f64>(id)).unwrap_or(0.0);
    if copied {
        request_repaint_tier(RepaintTier::ClockOrSpinner);
    }
    if button(
        ui,
        (id, "cp"),
        Some(if copied {
            IconKind::Check
        } else {
            IconKind::Copy
        }),
        if copied { "Copied" } else { label },
        if copied {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        },
        28.0,
    )
    .clicked()
    {
        ui.ctx().copy_text(text.to_owned());
        ui.ctx().data_mut(|d| d.insert_temp(id, now + 1.5));
        true
    } else {
        false
    }
}

#[allow(dead_code)]
pub fn star_rating(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    rating: &mut u8,
    max_stars: u8,
) -> bool {
    let mut changed = false;
    let pal = design_palette();
    ui.push_id(id_salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for i in 1..=max_stars.clamp(3, 5) {
                let on = *rating >= i;
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                paint_icon(
                    ui.painter(),
                    r.shrink(3.0),
                    if on {
                        IconKind::StarFilled
                    } else {
                        IconKind::Star
                    },
                    if on {
                        token_color(pal.warning)
                    } else {
                        text_muted()
                    },
                );
                if resp.clicked() {
                    *rating = i;
                    changed = true;
                }
            }
        });
    });
    changed
}

#[allow(dead_code)]
pub fn password_strength(ui: &mut Ui, password: &str) {
    let mut score: u8 = 0;
    if password.len() >= 8 {
        score += 1;
    }
    if password.len() >= 12 {
        score += 1;
    }
    if password.chars().any(|c| c.is_ascii_uppercase())
        && password.chars().any(|c| c.is_ascii_lowercase())
    {
        score += 1;
    }
    if password
        .chars()
        .any(|c| c.is_ascii_digit() || !c.is_ascii_alphanumeric())
    {
        score += 1;
    }
    let pal = design_palette();
    let (lbl, col) = match score {
        0..=1 => ("Weak", token_color(pal.danger)),
        2 => ("Fair", token_color(pal.warning)),
        3 => ("Good", accent_color()),
        _ => ("Strong", token_color(pal.success)),
    };
    let frac = (f32::from(score) / 4.0).clamp(0.05, 1.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Strength").size(11.0).color(text_muted()));
        ui.label(
            RichText::new(lbl)
                .size(11.0)
                .family(mono_family())
                .color(col),
        );
    });
    stage_bar(
        ui,
        &[(frac, col), ((1.0 - frac).max(0.0), border_subtle())],
        6.0,
    );
}

#[allow(dead_code)]
pub fn slide_to_confirm(ui: &mut Ui, id: Id, label: &str, fill_col: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().clamp(180.0, 320.0), 36.0),
        Sense::click_and_drag(),
    );
    let mut sp = ui
        .ctx()
        .data(|d| d.get_temp::<SpringState>(id))
        .unwrap_or_else(|| SpringState::at(0.0));
    let mut confirmed = false;
    if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let drag_t =
            ((pos.x - (rect.left() + 18.0)) / (rect.width() - 36.0).max(1.0)).clamp(0.0, 1.0);
        sp.value = drag_t;
        sp.velocity = 0.0;
    } else {
        if resp.drag_stopped() && sp.value >= 0.90 {
            confirmed = true;
        }
        if sp.step(0.0, SpringSpec::QUICK, frame_dt(ui), motion_pref(ui)) {
            request_repaint_tier(RepaintTier::Continuous);
        }
    }
    let progress = sp.value.clamp(0.0, 1.0);
    ui.ctx().data_mut(|d| d.insert_temp(id, sp));
    if ui.is_rect_visible(rect) {
        let pal = design_palette();
        let p = ui.painter();
        paint_nsm_surface(
            p,
            rect,
            12,
            token_color(pal.surface_secondary),
            token_color(pal.border_subtle),
            0,
            resp.has_focus(),
        );
        if progress > 0.01 {
            p.rect_filled(
                Rect::from_min_size(rect.min, vec2(rect.width() * progress, rect.height())),
                CornerRadius::same(12),
                fill_col.gamma_multiply(0.30),
            );
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(12.0, semibold_family()),
            text_secondary(),
        );
        let kr = Rect::from_center_size(
            pos2(
                rect.left() + 18.0 + progress * (rect.width() - 36.0),
                rect.center().y,
            ),
            Vec2::splat(28.0),
        );
        paint_nsm_surface(p, kr, 8, fill_col, Color32::from_white_alpha(40), 28, false);
        paint_icon(p, kr.shrink(6.0), IconKind::ChevronRight, Color32::WHITE);
    }
    confirmed
}

#[allow(dead_code)]
pub fn swatch_fan(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    colors: &[Color32],
    selected: &mut usize,
) -> bool {
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, &col) in colors.iter().enumerate() {
                let is_sel = *selected == i;
                let (r, resp) = ui.allocate_exact_size(
                    vec2(24.0, if is_sel { 32.0 } else { 26.0 }),
                    Sense::click(),
                );
                ui.painter().rect_filled(r, CornerRadius::same(8), col);
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(8),
                    Stroke::new(
                        if is_sel { 2.0_f32 } else { 1.0_f32 },
                        if is_sel {
                            Color32::WHITE
                        } else {
                            border_subtle()
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                if resp.clicked() && !is_sel {
                    *selected = i;
                    changed = true;
                }
            }
        });
    });
    changed
}

#[allow(dead_code)]
pub fn detent_dial(
    ui: &mut Ui,
    id: Id,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let _ = id;
    let (min, max) = (*range.start(), *range.end());
    let span = (max - min).max(1e-5);
    let mut changed = false;
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().clamp(140.0, 220.0), 32.0),
        Sense::click_and_drag(),
    );
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *value = (min + ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) * span)
            .round()
            .clamp(min, max);
        changed = true;
    }
    if ui.is_rect_visible(rect) {
        let pal = design_palette();
        let p = ui.painter();
        paint_nsm_surface(
            p,
            rect,
            8,
            token_color(pal.surface_secondary),
            token_color(pal.border_subtle),
            0,
            resp.has_focus(),
        );
        for i in 0..=16usize {
            let x = rect.left() + 8.0 + (i as f32 / 16.0) * (rect.width() - 16.0);
            let h = if i % 4 == 0 { 12.0 } else { 6.0 };
            p.vline(
                x,
                (rect.bottom() - h - 2.0)..=(rect.bottom() - 2.0),
                Stroke::new(1.0_f32, text_muted().gamma_multiply(0.55)),
            );
        }
        let nx =
            rect.left() + 8.0 + ((*value - min) / span).clamp(0.0, 1.0) * (rect.width() - 16.0);
        p.vline(
            nx,
            (rect.top() + 3.0)..=(rect.bottom() - 3.0),
            Stroke::new(2.0_f32, accent_color()),
        );
        {
            use std::fmt::Write as _;
            let mut db = StackBuf::<16>::new();
            let _ = write!(db, "{:.0}{suffix}", *value);
            p.text(
                pos2(rect.right() - 8.0, rect.top() + 9.0),
                Align2::RIGHT_CENTER,
                db.as_str(),
                FontId::new(10.5, mono_family()),
                text_primary(),
            );
        }
    }
    changed
}

#[allow(dead_code)]
pub fn before_after(
    ui: &mut Ui,
    id: Id,
    split: &mut f32,
    left_label: &str,
    right_label: &str,
) -> bool {
    let _ = id;
    let mut changed = false;
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().max(200.0), 48.0),
        Sense::click_and_drag(),
    );
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *split = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.1, 0.9);
        changed = true;
    }
    if ui.is_rect_visible(rect) {
        let pal = design_palette();
        let p = ui.painter();
        let sx = rect.left() + split.clamp(0.1, 0.9) * rect.width();
        p.rect_filled(
            Rect::from_min_max(rect.min, pos2(sx, rect.bottom())),
            CornerRadius::same(8),
            token_color(pal.surface_secondary),
        );
        p.rect_filled(
            Rect::from_min_max(pos2(sx, rect.top()), rect.max),
            CornerRadius::same(8),
            accent_color().gamma_multiply(0.14),
        );
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
        p.vline(sx, rect.y_range(), Stroke::new(2.0_f32, accent_color()));
        p.circle_filled(pos2(sx, rect.center().y), 6.0, accent_color());
        p.text(
            pos2(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            left_label,
            FontId::new(11.0, mono_family()),
            text_secondary(),
        );
        p.text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            right_label,
            FontId::new(11.0, mono_family()),
            text_primary(),
        );
    }
    changed
}

#[allow(dead_code)]
pub fn shortcut_keyboard(ui: &mut Ui, lit_keys: &[&str]) {
    let pal = design_palette();
    let rows: [&[&str]; 3] = [
        &["ESC", "1", "2", "3", "4", "5", "6", "7", "8", "9"],
        &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
        &["CTRL", "ALT", "SHIFT", "K", "S", "F", "Z", "L", "H"],
    ];
    Frame::new()
        .fill(token_color(pal.surface_secondary))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(8))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for row in rows {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for &k in row {
                            let lit = lit_keys.iter().any(|x| x.eq_ignore_ascii_case(k));
                            let (kr, _) = ui.allocate_exact_size(
                                vec2(if k.len() > 2 { 44.0 } else { 26.0 }, 24.0),
                                Sense::hover(),
                            );
                            paint_nsm_surface(
                                ui.painter(),
                                kr,
                                4,
                                if lit {
                                    accent_color().gamma_multiply(0.22)
                                } else {
                                    token_color(pal.surface_primary)
                                },
                                if lit {
                                    accent_color()
                                } else {
                                    token_color(pal.border_subtle)
                                },
                                if lit { 20 } else { 0 },
                                false,
                            );
                            ui.painter().text(
                                kr.center(),
                                Align2::CENTER_CENTER,
                                k,
                                FontId::new(10.0, mono_family()),
                                if lit {
                                    accent_color()
                                } else {
                                    text_secondary()
                                },
                            );
                        }
                    });
                }
            });
        });
}

#[allow(dead_code)]
pub fn timeline(ui: &mut Ui, steps: &[(&str, &str)], active_step: usize) {
    let pal = design_palette();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for (i, &(title, sub)) in steps.iter().enumerate() {
            let col = if i < active_step {
                token_color(pal.success)
            } else if i == active_step {
                accent_color()
            } else {
                border_subtle()
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (dr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                ui.painter().circle_filled(
                    dr.center(),
                    if i == active_step { 5.0 } else { 3.5 },
                    col,
                );
                ui.label(
                    RichText::new(title)
                        .size(12.0)
                        .family(if i == active_step {
                            semibold_family()
                        } else {
                            egui::FontFamily::Proportional
                        })
                        .color(if i <= active_step {
                            text_primary()
                        } else {
                            text_muted()
                        }),
                );
                if !sub.is_empty() {
                    ui.label(
                        RichText::new(sub)
                            .size(11.0)
                            .family(mono_family())
                            .color(text_muted()),
                    );
                }
            });
        }
    });
}

#[allow(dead_code)]
pub fn notification_center(ui: &mut Ui, entries: &[(ControlStatus, &str, &str)]) {
    if entries.is_empty() {
        empty_state(
            ui,
            IconKind::Check,
            "All caught up",
            "Recent local saves, exports, and sync events appear here.",
            None,
        );
        return;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for (i, &(st, title, detail)) in entries.iter().take(6).enumerate() {
            let _ = task_row(
                ui,
                ("notif_c", i),
                title,
                st,
                if detail.is_empty() {
                    None
                } else {
                    Some(detail)
                },
            );
        }
    });
}

/// Unified NSM UI outline scroll-index scrubber (re-exported from internal physics backend).
#[inline]
pub fn scroll_index(ui: &mut Ui, id: Id, norm: &mut f32, ticks: usize) -> bool {
    crate::ui::kokonut_suite::scroll_index(ui, id, norm, ticks)
}

/// Unified NSM UI morphing status island pill.
#[allow(dead_code)]
#[inline]
pub fn status_island(
    ui: &mut Ui,
    id: Id,
    mode: notesys_design_system::kokonut_extra::IslandMode,
    text: &str,
) -> Response {
    crate::ui::kokonut_suite::status_island(ui, id, mode, text)
}
