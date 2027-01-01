//! NSM UI status displays, progress gauges, docks, breadcrumbs, tabs, and interactive controls.

use super::ButtonVariant;
use super::StackBuf;
use super::button;
use super::frame_dt;
use super::motion_pref;
use crate::perf::RepaintTier;
use crate::perf::request_repaint_tier;
use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::kokonut;
use crate::ui::spoken::Tip as _;
use crate::ui::theme::accent_color;
use crate::ui::theme::border_subtle;
use crate::ui::theme::design_palette;
use crate::ui::theme::is_dark;
use crate::ui::theme::mono_family;
use crate::ui::theme::semibold_family;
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
use notesys_design_system::motion::MotionPreference;
use notesys_design_system::motion::SpringSpec;
use notesys_design_system::motion::SpringState;
use notesys_design_system::nsm::ButtonSize;
use notesys_design_system::nsm::ControlStatus;
use notesys_design_system::nsm::OdometerClockState;

/// Honest UI explicit status indicator badge (never fabricates loading or optimistic state).
pub fn status_badge(ui: &mut Ui, status: ControlStatus, label: &str) {
    let pal = design_palette();
    let col = match status {
        ControlStatus::Idle => text_secondary(),
        ControlStatus::Loading => accent_color(),
        ControlStatus::Success => token_color(pal.success),
        ControlStatus::Error => token_color(pal.danger),
    };
    // On a bar the dot and the word are enough.
    let plain = crate::ui::theme::control_radius(0) > 0;
    let reduced = motion_pref(ui) != MotionPreference::Full;
    let pulse = if status == ControlStatus::Loading && !reduced {
        request_repaint_tier(RepaintTier::ClockOrSpinner);
        let t = ui.ctx().input(|i| i.time) as f32;
        0.55 + 0.45 * (t * 4.2).sin().abs()
    } else {
        1.0
    };
    Frame::new()
        .fill(col.gamma_multiply(if plain {
            0.0
        } else if is_dark() {
            0.14
        } else {
            0.10
        }))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 4))
        .stroke(Stroke::new(
            1.0_f32,
            col.gamma_multiply(if plain { 0.0 } else { 0.32 }),
        ))
        .show(ui, |ui| {
            // 28 px in all, as tall as the buttons beside it.
            ui.spacing_mut().interact_size.y = 20.0;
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
                        .family(if plain {
                            egui::FontFamily::Proportional
                        } else {
                            mono_family()
                        })
                        .color(if plain { text_secondary() } else { col }),
                );
            });
        });
}

/// BoardUI interactive Breadcrumb trail. Returns clicked crumb index, if any.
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
                paint_icon(
                    ui.painter(),
                    cr,
                    crate::ui::dir::onward_icon(),
                    text_muted(),
                );
            }
        }
    });
    clicked
}

/// BoardUI "Close Button — the little ×, done properly": tactile 28×28 vector close trigger.
pub fn close_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    tip: &str,
) -> Response {
    button(
        ui,
        id_salt,
        Some(IconKind::Close),
        "",
        ButtonVariant::Ghost,
        ButtonSize::Sm.height_px(),
    )
    .tip(tip)
}

/// BoardUI square icon-only button (`Icon Button`) with 1 px hairline and tactile press.
pub fn icon_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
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
    button(ui, id_salt, Some(icon), "", variant, size.height_px()).tip(tip)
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

/// Nexus UI Animated Odometer Countdown (`MM:SS` or `HH:MM:SS` with spring digit roll).
pub fn odometer(
    ui: &mut Ui,
    id: Id,
    total_secs: u64,
    show_hours: bool,
    font_size: f32,
    ink: Color32,
) {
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

    let start = if show_hours { 0 } else { 2 };
    let font = FontId::new(font_size, mono_family());
    let cell_w = (font_size * 0.72).max(14.0);
    let cell_h = (font_size * 1.35).max(24.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, digit) in state.digits.iter().enumerate().skip(start) {
            if i > start && i.is_multiple_of(2) {
                ui.label(
                    RichText::new(":")
                        .font(font.clone())
                        .color(ink.gamma_multiply(0.6)),
                );
            }
            let (rect, _) = ui.allocate_exact_size(vec2(cell_w, cell_h), Sense::hover());
            let p = ui.painter();
            p.rect(
                rect,
                CornerRadius::same(4),
                ink.gamma_multiply(0.09),
                Stroke::new(1.0_f32, ink.gamma_multiply(0.12)),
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
                ink,
            );
            if frac > 0.02 {
                buf[0] = b'0' + ((d_lo + 1) % 10);
                let s_hi = std::str::from_utf8(&buf).unwrap_or("0");
                clip.text(
                    pos2(rect.center().x, rect.center().y + (1.0 - frac) * cell_h),
                    Align2::CENTER_CENTER,
                    s_hi,
                    font.clone(),
                    ink,
                );
            }
        }
    });
}

/// Kokonut UI floating Unsaved Changes bar (`N unsaved changes · Revert · Save changes`).
/// Returns `Some(true)` on Save, `Some(false)` on Revert.
pub fn unsaved_bar(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    edited_count: usize,
) -> Option<bool> {
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let sp_id = ui.scope_id().with((&id_salt, "nsm_unsaved_reveal"));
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
        let bar_stroke = if is_dark() {
            Color32::from_white_alpha(18)
        } else {
            Color32::from_black_alpha(18)
        };
        Frame::new()
            .fill(token_color(pal.surface_elevated))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(12, 8))
            .stroke(Stroke::new(1.0_f32, bar_stroke))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    use std::fmt::Write as _;
                    let mut ubuf = StackBuf::<40>::new();
                    let label = if edited_count == 1 {
                        crate::i18n::say("1 unsaved change")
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
                            crate::i18n::say("Save changes"),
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
                            crate::i18n::say("Revert"),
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
        ui.label(
            RichText::new(crate::i18n::say("Navigate"))
                .size(11.0)
                .color(text_muted()),
        );
        ui.add_space(4.0);
        keycap(ui, "↵");
        ui.label(
            RichText::new(crate::i18n::say("Open"))
                .size(11.0)
                .color(text_muted()),
        );
        ui.add_space(4.0);
        keycap(ui, "ESC");
        ui.label(
            RichText::new(crate::i18n::say("Close"))
                .size(11.0)
                .color(text_muted()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            use std::fmt::Write as _;
            let mut ibuf = StackBuf::<24>::new();
            let many = crate::i18n::say(if result_count == 1 {
                "{} result"
            } else {
                "{} results"
            });
            let _ = write!(ibuf, "{}", many.replace("{}", &result_count.to_string()));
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

/// Unified truthful background activity ticker (`Syncing...`, `Indexing...`) — zero AI branding.
#[inline]
pub fn status_ticker(ui: &mut Ui, id: Id, messages: &[&'static str], show_elapsed: bool) {
    kokonut::ai_text_loading(ui, id, messages, show_elapsed);
}

/// Unified shared refractive Liquid Slider (keyboard arrows/Home/End + logarithmic + step support).
#[inline]
pub fn slider<'a, T: egui::emath::Numeric>(
    value: &'a mut T,
    range: std::ops::RangeInclusive<T>,
) -> crate::ui::widgets::LiquidSlider<'a, T> {
    crate::ui::widgets::LiquidSlider::new(value, range)
}

/// Unified shared Liquid Switch for immediate-effect settings.
#[inline]
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    crate::ui::widgets::switch(ui, on)
}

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
        if copied {
            crate::i18n::say("Copied")
        } else {
            label
        },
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

/// Unified NSM UI outline scroll-index scrubber (re-exported from internal physics backend).
#[inline]
pub fn scroll_index(ui: &mut Ui, id: Id, norm: &mut f32, ticks: usize) -> bool {
    crate::ui::kokonut_suite::scroll_index(ui, id, norm, ticks)
}
