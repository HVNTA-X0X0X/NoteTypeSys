//! NSM UI — NoteTypeSys's Single Unified, Interlaced Native Rust/`egui` UI System.
//!
//! - [`charts`]: data visualizations (donut, funnel, heatmap)
//! - [`motion`]: spring motion primitives & animations
//! - [`forms`]: form fields, pickers, pagination, splitters, checkboxes, radio groups, and token inputs
//! - [`widgets`]: progress gauges, docks, badges, breadcrumbs, dividers, rings, tabs, and rich controls

#[allow(unused_imports)]
pub use notesys_design_system::kokonut::DynamicTextMode;
#[allow(unused_imports)]
pub use notesys_design_system::nsm::{ButtonSize, ControlStatus, FieldValidity, TypeRole};

pub mod charts;
pub mod forms;
pub mod motion;
pub mod widgets;

#[allow(unused_imports)]
pub use super::folder_3d_peek::{
    Folder3DOutput, Folder3DState, PeekCardItem, paint_interactive_folder, paint_static_folder,
};
#[allow(unused_imports)]
pub use super::kokonut::{
    bento_card, paint_dust_disintegration_mesh, smooth_tab, smooth_tab_compact,
};
#[allow(unused_imports)]
pub use super::kokonut_suite::{
    FLICK_CARD_H, FLICK_CARD_W, FlickCardResponse, FlickPassContent, flick_card, flick_card_sized,
    flick_pass_number, split_flap_board,
};
#[allow(unused_imports)]
pub use super::magic_ui::{
    BlurFadeDirection, ShineBorderConfig, ShinePreset, ThemeTransitionConfig, TransitionVariant,
    animated_theme_toggler, blur_fade, blur_fade_dir, paint_shine_border,
    request_animated_theme_toggle, reset_blur_fade, set_shine_border_config,
    set_theme_transition_config, shine_border_config, theme_transition_config,
};
pub use charts::*;
pub use forms::*;
pub use motion::*;
#[allow(unused_imports)]
pub use notesys_design_system::kokonut_extra::FlickAxis;
pub use widgets::*;

use crate::perf::RepaintTier;
use crate::perf::request_repaint_tier;
use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::motion as ui_motion;
use crate::ui::theme::accent_color;
use crate::ui::theme::card_fill;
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
use crate::ui::theme::top_highlight;
use egui::Align2;
use egui::Color32;
use egui::CornerRadius;
use egui::FontId;
use egui::Frame;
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

#[inline]
pub(crate) fn motion_pref(ui: &Ui) -> MotionPreference {
    if ui_motion::reduced(ui.ctx()) {
        MotionPreference::Reduced
    } else {
        MotionPreference::Full
    }
}

/// Zero-allocation ASCII case-insensitive substring match (avoids `.to_ascii_lowercase()` heap churn).
#[inline]
pub(crate) fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let hb = haystack.as_bytes();
        let nb = needle_lower.as_bytes();
        if nb.len() > hb.len() {
            return false;
        }
        hb.windows(nb.len())
            .any(|w| w.iter().zip(nb).all(|(&a, &b)| a.to_ascii_lowercase() == b))
    } else {
        haystack.to_ascii_lowercase().contains(needle_lower)
    }
}

pub(crate) fn frame_dt(ui: &Ui) -> f32 {
    ui.input(|i| i.stable_dt).clamp(0.001, 0.033)
}

/// Zero-allocation stack string formatter for per-frame UI counters, percentages, and badges.
pub(crate) struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> std::fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let avail = N.saturating_sub(self.len);
        let bytes = s.as_bytes();
        let copy_len = bytes.len().min(avail);
        if copy_len > 0 {
            // Never split a multi-byte UTF-8 sequence when truncating at buffer boundary.
            let mut end = copy_len;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            self.buf[self.len..self.len + end].copy_from_slice(&bytes[..end]);
            self.len += end;
        }
        Ok(())
    }
}

/// Shared accessible 2 px keyboard focus ring drawn consistently across interactive NSM UI controls.
#[inline]
pub(crate) fn paint_nsm_focus_ring(painter: &egui::Painter, rect: Rect, radius: f32) {
    painter.rect_stroke(
        rect.expand(1.5),
        radius + 1.5,
        Stroke::new(
            2.0_f32,
            token_color(design_palette().focus_ring).gamma_multiply(0.85),
        ),
        egui::StrokeKind::Outside,
    );
}

/// Shared NSM UI surface renderer: 1 px hairline rim + dark-mode top specular catchlight +
/// optional keyboard focus ring so every control shares the exact same physical material.
#[inline]
pub(crate) fn paint_nsm_surface(
    painter: &egui::Painter,
    rect: Rect,
    radius: u8,
    fill: Color32,
    border: Color32,
    specular_alpha: u8,
    focused: bool,
) {
    painter.rect(
        rect,
        CornerRadius::same(radius),
        fill,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let _ = specular_alpha;
    if focused {
        paint_nsm_focus_ring(painter, rect, f32::from(radius));
    }
}

/// Resolve an `egui::FontId` from a BoardUI `TypeRole`.
#[allow(dead_code)]
#[inline]
pub fn role_font(role: TypeRole) -> FontId {
    let family = if role.is_mono() {
        mono_family()
    } else if role.is_semibold() {
        semibold_family()
    } else {
        egui::FontFamily::Proportional
    };
    FontId::new(role.size_px(), family)
}

/// Unified NSM UI button semantic variant.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Tactile NSM UI button (`0.97` spring press, 1 px hairline border, specular rim).
pub fn button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    icon: Option<IconKind>,
    label: &str,
    variant: ButtonVariant,
    height: f32,
) -> Response {
    let pal = design_palette();
    let font = FontId::new(
        if height <= 28.0 { 11.5 } else { 12.5 },
        if matches!(variant, ButtonVariant::Primary | ButtonVariant::Danger) {
            semibold_family()
        } else {
            egui::FontFamily::Proportional
        },
    );
    let text_w = if label.is_empty() {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), text_primary())
            .size()
            .x
    };
    let icon_w = if icon.is_some() { 16.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        6.0
    } else {
        0.0
    };
    let pad_x = if label.is_empty() { 8.0 } else { 12.0 };
    let desired = vec2((text_w + icon_w + gap + pad_x * 2.0).max(height), height);

    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    resp.widget_info(|| {
        let accessible_label = if !label.is_empty() {
            label.to_owned()
        } else {
            icon.map_or_else(|| "Action".to_owned(), |icon| format!("{icon:?}"))
        };
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), accessible_label)
    });
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let bid = ui.id().with(id_salt);
        let hov = ui_motion::hover_fade(ctx, bid.with("hov"), resp.hovered());
        let sc = ui_motion::tactile_scale(
            ctx,
            bid.with("sc"),
            resp.hovered(),
            resp.is_pointer_button_down_on(),
        );
        let body = rect.scale_from_center(sc);
        let radius = if height <= 28.0 { 8.0_f32 } else { 12.0_f32 };

        let (fill, border, fg) = match variant {
            ButtonVariant::Primary => (
                accent_color().gamma_multiply(1.0 + 0.08 * hov),
                token_color(pal.border_subtle),
                Color32::WHITE,
            ),
            ButtonVariant::Danger => (
                token_color(pal.danger).gamma_multiply(1.0 + 0.08 * hov),
                token_color(pal.border_subtle),
                Color32::WHITE,
            ),
            ButtonVariant::Secondary => (
                fill_control().lerp_to_gamma(token_color(pal.surface_elevated), hov),
                token_color(pal.border_subtle).lerp_to_gamma(token_color(pal.border_strong), hov),
                text_primary(),
            ),
            ButtonVariant::Ghost => {
                let bg = if hov > 0.01 {
                    if is_dark() {
                        Color32::from_white_alpha((18.0 * hov) as u8)
                    } else {
                        Color32::from_black_alpha((12.0 * hov) as u8)
                    }
                } else {
                    Color32::TRANSPARENT
                };
                let bd = if hov > 0.01 {
                    token_color(pal.border_subtle)
                } else {
                    Color32::TRANSPARENT
                };
                (bg, bd, text_secondary().lerp_to_gamma(text_primary(), hov))
            }
        };

        let (fill, border, fg) = if ui.is_enabled() {
            (fill, border, fg)
        } else {
            (
                fill.gamma_multiply(0.35),
                border.gamma_multiply(0.4),
                text_muted(),
            )
        };
        let p = ui.painter();
        if fill != Color32::TRANSPARENT || border != Color32::TRANSPARENT {
            p.rect(
                body,
                radius,
                fill,
                Stroke::new(1.0_f32, border),
                egui::StrokeKind::Inside,
            );
            if is_dark()
                && ui.is_enabled()
                && matches!(
                    variant,
                    ButtonVariant::Primary | ButtonVariant::Secondary | ButtonVariant::Danger
                )
            {
                top_highlight(
                    p,
                    body,
                    radius,
                    if matches!(variant, ButtonVariant::Primary) {
                        36
                    } else {
                        18
                    },
                );
            }
        }

        let content_w = icon_w + gap + text_w;
        let mut x = body.center().x - content_w * 0.5;
        if let Some(ic) = icon {
            let ir = Rect::from_center_size(pos2(x + 8.0, body.center().y), Vec2::splat(14.0));
            paint_icon(p, ir, ic, fg);
            x += icon_w + gap;
        }
        if !label.is_empty() {
            p.text(
                pos2(x, body.center().y),
                Align2::LEFT_CENTER,
                label,
                font,
                fg,
            );
        }
        if resp.has_focus() {
            paint_nsm_focus_ring(p, body, radius);
        }
    }
    resp
}

/// BoardUI Sidebar Quick Search trigger bar with inline `Ctrl+K` keycap badge.
pub fn search_trigger(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    placeholder: &str,
    shortcut: &str,
) -> Response {
    let pal = design_palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let sid = ui.id().with(id_salt);
        let hov = ui_motion::hover_fade(ctx, sid.with("hov"), resp.hovered());
        let sc = ui_motion::press_scale(
            ctx,
            sid.with("prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        let bg = token_color(pal.surface_secondary)
            .lerp_to_gamma(token_color(pal.surface_elevated), hov);
        let bd = token_color(pal.border_subtle).lerp_to_gamma(token_color(pal.border_strong), hov);
        let p = ui.painter();
        paint_nsm_surface(
            p,
            body,
            12,
            bg,
            bd,
            (12.0 + 10.0 * hov) as u8,
            resp.has_focus(),
        );
        let icon_r =
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(14.0));
        paint_icon(
            p,
            icon_r,
            IconKind::Search,
            text_muted().lerp_to_gamma(text_primary(), hov),
        );
        p.text(
            pos2(rect.left() + 34.0, rect.center().y),
            Align2::LEFT_CENTER,
            placeholder,
            FontId::proportional(12.5),
            text_muted().lerp_to_gamma(text_secondary(), hov),
        );
        let kbd_font = FontId::new(10.0, mono_family());
        let kbd_w = (shortcut.chars().count() as f32 * 6.2 + 10.0).max(24.0);
        let kbd_r = Rect::from_min_size(
            pos2(rect.right() - kbd_w - 6.0, rect.center().y - 10.0),
            vec2(kbd_w, 20.0),
        );
        p.rect(
            kbd_r,
            CornerRadius::same(4),
            token_color(pal.surface_primary),
            Stroke::new(1.0_f32, token_color(pal.border_subtle)),
            egui::StrokeKind::Inside,
        );
        p.text(
            kbd_r.center(),
            Align2::CENTER_CENTER,
            shortcut,
            kbd_font,
            text_secondary(),
        );
    }
    resp
}

/// BoardUI Sidebar navigation item with active 3 px accent rail, spring hover, and optional counter badge.
pub fn nav_item(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    icon: IconKind,
    label: &str,
    active: bool,
    badge_count: Option<usize>,
) -> Response {
    let pal = design_palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let nid = ui.id().with(id_salt);
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hov = ui_motion::hover_fade(ctx, nid.with("hov"), resp.hovered() && !active);
        let sc = ui_motion::press_scale(
            ctx,
            nid.with("prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        let p = ui.painter();

        if active {
            p.rect(
                body,
                CornerRadius::same(12),
                sidebar_active(),
                Stroke::new(1.0_f32, accent_color().gamma_multiply(0.32)),
                egui::StrokeKind::Inside,
            );
            if is_dark() {
                top_highlight(p, body, 12.0, 22);
            }
            let rail = Rect::from_min_size(
                pos2(body.left() + 4.0, body.center().y - 8.0),
                vec2(3.0, 16.0),
            );
            p.rect_filled(rail, 2.0_f32, accent_color());
        } else if hov > 0.01 {
            let fill = if is_dark() {
                Color32::from_white_alpha((14.0 * hov) as u8)
            } else {
                Color32::from_black_alpha((10.0 * hov) as u8)
            };
            p.rect_filled(body, CornerRadius::same(12), fill);
        }

        let icon_r =
            Rect::from_center_size(pos2(body.left() + 24.0, body.center().y), Vec2::splat(18.0));
        let icon_col = if active {
            accent_color()
        } else {
            text_secondary().lerp_to_gamma(text_primary(), hov)
        };
        paint_icon(p, icon_r, icon, icon_col);

        let text_col = if active {
            text_primary()
        } else {
            text_secondary().lerp_to_gamma(text_primary(), hov.max(0.45))
        };
        let label_font = FontId::new(
            14.0,
            if active {
                semibold_family()
            } else {
                egui::FontFamily::Proportional
            },
        );
        p.text(
            pos2(body.left() + 44.0, body.center().y),
            Align2::LEFT_CENTER,
            label,
            label_font,
            text_col,
        );

        if let Some(count) = badge_count.filter(|&c| c > 0) {
            use std::fmt::Write as _;
            let mut cbuf = StackBuf::<8>::new();
            let count_txt = if count > 999 {
                "999+"
            } else {
                let _ = write!(cbuf, "{count}");
                cbuf.as_str()
            };
            let c_font = FontId::new(10.5, mono_family());
            let cw = (count_txt.len() as f32 * 6.5 + 12.0).max(24.0);
            let cr = Rect::from_min_size(
                pos2(body.right() - cw - 8.0, body.center().y - 10.0),
                vec2(cw, 20.0),
            );
            let c_bg = if active {
                accent_color().gamma_multiply(0.18)
            } else {
                token_color(pal.surface_secondary)
            };
            let c_bd = if active {
                accent_color().gamma_multiply(0.30)
            } else {
                token_color(pal.border_subtle)
            };
            p.rect(
                cr,
                CornerRadius::same(8),
                c_bg,
                Stroke::new(1.0_f32, c_bd),
                egui::StrokeKind::Inside,
            );
            p.text(
                cr.center(),
                Align2::CENTER_CENTER,
                count_txt,
                c_font,
                if active { accent_color() } else { text_muted() },
            );
        }
        if resp.has_focus() {
            paint_nsm_focus_ring(p, body, 12.0);
        }
    }
    resp
}

/// Honest UI grouped container (`Frame` / `Card`) with 1 px hairline border, optional header & footer.
#[allow(dead_code)]
pub fn card<R>(
    ui: &mut Ui,
    header: Option<&str>,
    footer: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let pal = design_palette();
    if let Some(h) = header.filter(|s| !s.is_empty()) {
        ui.add_space(8.0);
        super::widgets::all_caps_label(ui, h, 11.0, text_muted());
        ui.add_space(4.0);
    }
    let inner = Frame::new()
        .fill(card_fill())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
        .show(ui, add);
    if is_dark() {
        top_highlight(ui.painter(), inner.response.rect, 12.0, 18);
    }
    if let Some(f) = footer.filter(|s| !s.is_empty()) {
        ui.add_space(4.0);
        ui.label(RichText::new(f).size(11.5).color(text_muted()));
    }
    inner.inner
}

/// Honest UI form field wrapper: consistent label, control slot, hint, and validation feedback.
#[allow(dead_code)]
pub fn field<R>(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    validity: FieldValidity,
    feedback: Option<&str>,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let pal = design_palette();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(
            RichText::new(label)
                .size(12.5)
                .family(semibold_family())
                .color(text_primary()),
        );
        let border = token_color(validity.border_color(pal));
        let out = Frame::new()
            .fill(token_color(pal.surface_secondary))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 4))
            .stroke(Stroke::new(1.0_f32, border))
            .show(ui, control)
            .inner;
        if let Some(msg) = feedback.filter(|s| !s.is_empty()) {
            let col = match validity {
                FieldValidity::Invalid => token_color(pal.danger),
                FieldValidity::Warning => token_color(pal.warning),
                FieldValidity::Valid => token_color(pal.success),
                FieldValidity::Neutral => text_muted(),
            };
            ui.label(RichText::new(msg).size(11.5).color(col));
        } else if let Some(h) = hint.filter(|s| !s.is_empty()) {
            ui.label(RichText::new(h).size(11.5).color(text_muted()));
        }
        out
    })
    .inner
}

/// Honest UI zero-slop Empty State card with optional single Von Restorff primary action.
pub fn empty_state(
    ui: &mut Ui,
    icon: IconKind,
    title: &str,
    description: &str,
    cta_label: Option<&str>,
) -> bool {
    let pal = design_palette();
    let mut clicked = false;
    Frame::new()
        .fill(token_color(pal.surface_primary))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(20))
        .stroke(Stroke::new(1.0_f32, token_color(pal.border_subtle)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (badge, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                ui.painter().circle_filled(
                    badge.center(),
                    20.0,
                    token_color(pal.surface_secondary),
                );
                ui.painter().circle_stroke(
                    badge.center(),
                    20.0,
                    Stroke::new(1.0_f32, token_color(pal.border_subtle)),
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(badge.center(), Vec2::splat(18.0)),
                    icon,
                    text_secondary(),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(description).size(12.0).color(text_muted()));
                if let Some(cta) = cta_label {
                    ui.add_space(12.0);
                    if button(
                        ui,
                        ("empty_cta", title),
                        None,
                        cta,
                        ButtonVariant::Primary,
                        32.0,
                    )
                    .clicked()
                    {
                        clicked = true;
                    }
                }
            });
        });
    clicked
}

/// BoardUI fused Button Group with concentric 4 px radii and hairline seams.
#[allow(dead_code)]
pub fn button_group<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut T,
    items: &[(T, &str)],
) -> bool {
    if items.is_empty() {
        return false;
    }
    let pal = design_palette();
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let mut changed = false;
    let total_w = ui
        .available_width()
        .min(items.len() as f32 * 96.0)
        .max(items.len() as f32 * 52.0);
    let (rect, group_resp) = ui.allocate_exact_size(vec2(total_w, 32.0), Sense::hover());

    let inner = rect.shrink(4.0);
    let cell_w = inner.width() / items.len() as f32;
    let mut active_idx = items.iter().position(|(v, _)| *v == *value).unwrap_or(0);

    let mut hovered_idx = None;
    let mut any_focused = group_resp.has_focus();
    for (i, (item_val, _)) in items.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(inner.left() + i as f32 * cell_w, inner.top()),
            vec2(cell_w, inner.height()),
        );
        let resp = ui.interact(cell, ui.id().with((&id_salt, i)), Sense::click());
        if resp.hovered() {
            hovered_idx = Some(i);
        }
        any_focused |= resp.has_focus();
        if resp.clicked() {
            resp.request_focus();
            if *value != *item_val {
                *value = *item_val;
                active_idx = i;
                changed = true;
            }
        }
    }

    if any_focused {
        let count = items.len();
        let mut next_idx = active_idx;
        ui.ctx().input(|i| {
            if i.key_pressed(egui::Key::ArrowRight) {
                next_idx = (active_idx + 1) % count;
            } else if i.key_pressed(egui::Key::ArrowLeft) {
                next_idx = (active_idx + count - 1) % count;
            }
        });
        if next_idx != active_idx {
            *value = items[next_idx].0;
            active_idx = next_idx;
            changed = true;
        }
    }

    let spring_id = ui.id().with((&id_salt, "nsm_grp_spring"));
    let mut pill_spring = ui.ctx().data_mut(|d| {
        d.get_temp::<SpringState>(spring_id)
            .unwrap_or_else(|| SpringState::at(active_idx as f32))
    });
    if pill_spring.step(active_idx as f32, SpringSpec::QUICK, dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(spring_id, pill_spring));

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        paint_nsm_surface(
            p,
            rect,
            12,
            token_color(pal.surface_secondary),
            token_color(pal.border_subtle),
            0,
            any_focused,
        );

        if let Some(hi) = hovered_idx
            && hi != active_idx
        {
            let hcell = Rect::from_min_size(
                pos2(inner.left() + hi as f32 * cell_w, inner.top()),
                vec2(cell_w, inner.height()),
            );
            p.rect_filled(
                hcell,
                CornerRadius::same(8),
                if is_dark() {
                    Color32::from_white_alpha(10)
                } else {
                    Color32::from_black_alpha(8)
                },
            );
        }

        let pill_x = inner.left() + pill_spring.value.clamp(0.0, (items.len() - 1) as f32) * cell_w;
        let pill_rect =
            Rect::from_min_size(pos2(pill_x, inner.top()), vec2(cell_w, inner.height()));
        paint_nsm_surface(
            p,
            pill_rect,
            8,
            token_color(pal.surface_elevated),
            token_color(pal.border_strong),
            22,
            false,
        );

        for (i, (_, label)) in items.iter().enumerate() {
            let cell = Rect::from_min_size(
                pos2(inner.left() + i as f32 * cell_w, inner.top()),
                vec2(cell_w, inner.height()),
            );
            let selected = i == active_idx;
            p.text(
                cell.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::new(
                    12.0,
                    if selected {
                        semibold_family()
                    } else {
                        egui::FontFamily::Proportional
                    },
                ),
                if selected {
                    text_primary()
                } else {
                    text_secondary()
                },
            );
        }
    }
    changed
}
