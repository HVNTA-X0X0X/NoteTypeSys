//! NSM UI — NoteTypeSys's Single Unified, Interlaced Native Rust/`egui` UI System.
//!
//! - [`charts`]: data visualizations (donut, funnel, heatmap)
//! - [`motion`]: spring motion primitives & animations
//! - [`forms`]: form fields, pickers, pagination, splitters, checkboxes, radio groups, and token inputs
//! - [`widgets`]: progress gauges, docks, badges, breadcrumbs, dividers, rings, tabs, and rich controls

#[allow(unused_imports)]
pub use notesys_design_system::nsm::{ButtonSize, ControlStatus, FieldValidity, TypeRole};

pub mod charts;
pub mod forms;
pub mod motion;
pub mod widgets;

pub use charts::*;
pub use forms::*;
pub use motion::*;
pub use widgets::*;

use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::motion as ui_motion;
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
use crate::ui::theme::{accent_color, accent_ink};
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

#[inline]
pub(crate) fn motion_pref(ui: &Ui) -> MotionPreference {
    if ui_motion::reduced(ui.ctx()) {
        MotionPreference::Reduced
    } else {
        MotionPreference::Full
    }
}

/// Zero-allocation case-insensitive substring match for ASCII needles across ANY UTF-8 haystack
/// (ASCII bytes `0x00..=0x7F` never appear inside multi-byte UTF-8 continuations), using a fast
/// first-byte prefilter. Falls back to Unicode lowercase only when `needle_lower` is non-ASCII.
#[inline]
pub(crate) fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.is_ascii() {
        let hb = haystack.as_bytes();
        let nb = needle_lower.as_bytes();
        let nlen = nb.len();
        if nlen > hb.len() {
            return false;
        }
        let first_lo = nb[0].to_ascii_lowercase();
        let first_hi = first_lo.to_ascii_uppercase();
        let end = hb.len() - nlen;
        let mut i = 0usize;
        while i <= end {
            let b = hb[i];
            if (b == first_lo || b == first_hi)
                && (nlen == 1 || hb[i + 1..i + nlen].eq_ignore_ascii_case(&nb[1..]))
            {
                return true;
            }
            i += 1;
        }
        false
    } else {
        haystack.to_lowercase().contains(needle_lower)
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// The app's button. Small and medium ones are rounded rectangles; from 36 points up they are
/// capsules. The space at the sides is twice the space above the text. A filled button has no
/// outline: the fill already says where it ends.
pub fn button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    icon: Option<IconKind>,
    label: &str,
    variant: ButtonVariant,
    height: f32,
) -> Response {
    button_wide(ui, id_salt, icon, label, variant, height, 0.0)
}

/// A [`button`] that is at least `width` wide.
pub fn button_wide(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    icon: Option<IconKind>,
    label: &str,
    variant: ButtonVariant,
    height: f32,
    width: f32,
) -> Response {
    let label = crate::i18n::say(label);
    let pal = design_palette();
    let font = FontId::new(
        if height < 28.0 { 11.5 } else { 12.5 },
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
    let pad_x = if label.is_empty() {
        8.0
    } else {
        (height - font.size * 1.25).max(8.0)
    };
    let desired = vec2(
        (text_w + icon_w + gap + pad_x * 2.0).max(height).max(width),
        height,
    );

    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    resp.widget_info(|| {
        let accessible_label = if !label.is_empty() {
            label.to_owned()
        } else {
            icon.map_or_else(
                || crate::i18n::say("Action").to_owned(),
                |icon| format!("{icon:?}"),
            )
        };
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), accessible_label)
    });
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let bid = ui.scope_id().with(id_salt);
        let hov = ui_motion::hover_fade(ctx, bid.with("hov"), resp.hovered());
        let sc = ui_motion::tactile_scale(
            ctx,
            bid.with("sc"),
            resp.hovered(),
            resp.is_pointer_button_down_on(),
        );
        let body = rect.scale_from_center(sc);
        let radius = match height {
            h if h >= 36.0 => h * 0.5,
            h if h > 24.0 => 8.0,
            _ => 6.0_f32,
        };
        let usual = radius as u8;
        let radius = f32::from(crate::ui::theme::control_radius(usual)).min(body.height() * 0.5);

        let wash = |strength: f32| {
            if is_dark() {
                Color32::from_white_alpha((strength * 1.4 * hov) as u8)
            } else {
                Color32::from_black_alpha((strength * hov) as u8)
            }
        };
        let (fill, over, fg) = match variant {
            ButtonVariant::Primary => (
                accent_color(),
                wash(16.0),
                crate::ui::theme::ink_on(accent_color()),
            ),
            ButtonVariant::Danger => (token_color(pal.danger), wash(16.0), Color32::WHITE),
            ButtonVariant::Secondary => (fill_control(), wash(10.0), text_primary()),
            ButtonVariant::Ghost => (
                Color32::TRANSPARENT,
                wash(12.0),
                text_secondary().lerp_to_gamma(text_primary(), hov),
            ),
        };
        let (fill, fg) = if ui.is_enabled() {
            (fill, fg)
        } else {
            (fill.gamma_multiply(0.35), text_muted())
        };
        let p = ui.painter();
        p.rect_filled(body, radius, fill);
        p.rect_filled(body, radius, over);

        let row = crate::ui::dir::row(body);
        let content_w = icon_w + gap + text_w;
        let mut x = body.center().x - content_w * 0.5;
        if let Some(ic) = icon {
            let ir = Rect::from_center_size(pos2(x + 8.0, body.center().y), Vec2::splat(14.0));
            let ir = row.rect(ir);
            crate::ui::live_icons::paint(ui, resp.id, ir, ic.slug(), fg);
            x += icon_w + gap;
        }
        if !label.is_empty() {
            row.text(
                p,
                pos2(x, body.center().y),
                Align2::LEFT_CENTER,
                label,
                font,
                fg,
            );
        }
        if crate::ui::theme::focus_shown(&resp) {
            paint_nsm_focus_ring(p, body, radius);
        }
    }
    resp
}

/// BoardUI Sidebar Quick Search trigger bar with inline `Ctrl+K` keycap badge.
pub fn search_trigger(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    placeholder: &str,
    shortcut: &str,
) -> Response {
    let placeholder = crate::i18n::say(placeholder);
    let pal = design_palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let sid = ui.scope_id().with(id_salt);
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
        let glass = crate::ui::floating::on();
        let p = ui.painter();
        paint_nsm_surface(
            p,
            body,
            crate::ui::theme::control_radius(12),
            if glass {
                crate::ui::theme::fill_control()
            } else {
                bg
            },
            if glass { Color32::TRANSPARENT } else { bd },
            (12.0 + 10.0 * hov) as u8,
            crate::ui::theme::focus_shown(&resp),
        );
        let row = crate::ui::dir::row(rect);
        let icon_r =
            Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(14.0));
        let icon_r = row.rect(icon_r);
        paint_icon(
            p,
            icon_r,
            IconKind::Search,
            text_muted().lerp_to_gamma(text_primary(), hov),
        );
        row.text(
            p,
            pos2(rect.left() + 40.0, rect.center().y),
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
        let kbd_r = row.rect(kbd_r);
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

/// The ground of a row in a list or sidebar. The selected one has a fill and nothing else: no
/// outline and no bar beside it.
pub fn paint_row(p: &egui::Painter, body: Rect, active: bool, hover: f32) {
    let radius = CornerRadius::same(8);
    if active {
        p.rect_filled(body, radius, sidebar_active());
    } else if hover > 0.01 {
        let fill = crate::ui::theme::toolbar_hover().gamma_multiply(hover);
        p.rect_filled(body, radius, fill);
    }
}

/// BoardUI Sidebar navigation item with active 3 px accent rail, spring hover, and optional counter badge.
pub fn nav_item(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    icon: IconKind,
    label: &str,
    active: bool,
    badge_count: Option<usize>,
) -> Response {
    let label = crate::i18n::say(label);
    nav_item_with(ui, id_salt, (icon, label), (active, active), badge_count)
}

/// Like [`nav_item`]. `active` marks where we are; `chosen` fills the row, unless a row below it
/// says more exactly where that is.
pub fn nav_item_with(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    (icon, label): (IconKind, &str),
    (active, chosen): (bool, bool),
    badge_count: Option<usize>,
) -> Response {
    let pal = design_palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let nid = ui.scope_id().with(id_salt);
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

        paint_row(p, body, chosen, hov);

        let row = crate::ui::dir::row(body);
        let icon_r =
            Rect::from_center_size(pos2(body.left() + 20.0, body.center().y), Vec2::splat(18.0));
        let icon_r = row.rect(icon_r);
        let icon_col = if active {
            accent_ink()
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
        // A long name ends in dots before the number.
        let room = if badge_count.is_some_and(|c| c > 0) {
            44.0
        } else {
            8.0
        };
        let mut job = egui::text::LayoutJob::simple_singleline(label.into(), label_font, text_col);
        job.wrap = egui::text::TextWrapping::truncate_at_width(body.width() - 40.0 - room);
        let words = p.layout_job(job);
        let at = pos2(body.left() + 40.0, body.center().y - words.size().y * 0.5);
        row.galley(p, at, words, text_col);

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
            let cr = row.rect(cr);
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
                if active { accent_ink() } else { text_muted() },
            );
        }
        if crate::ui::theme::focus_shown(&resp) {
            paint_nsm_focus_ring(p, body, 12.0);
        }
    }
    resp
}

/// Honest UI grouped container (`Frame` / `Card`) with 1 px hairline border, optional header & footer.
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
    if let Some(f) = footer.filter(|s| !s.is_empty()) {
        ui.add_space(4.0);
        ui.label(RichText::new(f).size(11.5).color(text_muted()));
    }
    inner.inner
}

/// A choice between a few things that are all in view. All parts are as wide as the widest as long as
/// that fits. The selection slides, and while it is held it is a lens over the labels that follows the
/// finger.
pub fn button_group<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    items: &[(T, &str)],
) -> bool {
    const INSET: f32 = 3.0;
    if items.is_empty() {
        return false;
    }
    let said: Vec<(T, &str)> = items
        .iter()
        .map(|(v, l)| (*v, crate::i18n::say(l)))
        .collect();
    let items = &said[..];
    let id = ui.scope_id().with(&id_salt);
    let count = items.len();
    let bold = FontId::new(12.5, semibold_family());
    let natural: Vec<f32> = ui.fonts_mut(|f| {
        let mut width = |l: &str| {
            f.layout_no_wrap(l.to_owned(), bold.clone(), Color32::WHITE)
                .size()
                .x
        };
        items
            .iter()
            .map(|(_, l)| (width(l) + 24.0).max(44.0))
            .collect()
    });
    let room = (ui.available_width() - 2.0 * INSET).max(count as f32 * 24.0);
    let widest = natural.iter().fold(0.0_f32, |a, b| a.max(*b));
    let sum: f32 = natural.iter().sum();
    let widths = if widest * count as f32 <= room {
        vec![widest; count]
    } else {
        natural.iter().map(|w| w * (room / sum).min(1.0)).collect()
    };
    let height = 32.0 * crate::ui::theme::surface_density();
    let size = vec2(widths.iter().sum::<f32>() + 2.0 * INSET, height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let row = crate::ui::dir::row(rect);
    let mut left = rect.left() + INSET;
    let cells: Vec<Rect> = (widths.iter())
        .map(|w| {
            let cell = Rect::from_min_size(
                pos2(left, rect.top() + INSET),
                vec2(*w, height - 2.0 * INSET),
            );
            left += w;
            row.rect(cell)
        })
        .collect();

    let before = items.iter().position(|(v, _)| v == value);
    let mut active = before;
    let (mut hovered, mut focused, mut held) = (None, None, false);
    for (i, cell) in cells.iter().enumerate() {
        let resp = ui.interact(*cell, id.with(i), Sense::click_and_drag());
        resp.widget_info(|| {
            let on = active == Some(i);
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, items[i].1)
        });
        if resp.hovered() {
            hovered = Some(i);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.has_focus() {
            focused = Some(i);
        }
        if resp.clicked() {
            active = Some(i);
        }
        if resp.is_pointer_button_down_on() {
            held = true;
            // Held, it goes along with the finger from part to part.
            if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                let x = row.x(at.x);
                let under = cells.iter().position(|c| x < row.rect(*c).right());
                active = under.or(Some(count - 1));
            }
        }
    }
    if let Some(at) = focused {
        let (mut right, mut left) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::ArrowLeft),
            )
        });
        if crate::i18n::is_rtl() {
            std::mem::swap(&mut right, &mut left);
        }
        if right || left {
            let next = if right {
                (at + 1) % count
            } else {
                (at + count - 1) % count
            };
            active = Some(next);
            ui.ctx().memory_mut(|m| m.request_focus(id.with(next)));
        }
    }
    if let Some(i) = active.filter(|_| active != before) {
        *value = items[i].0;
    }

    let feel = crate::ui::motion::FEEL_GLIDE;
    let ctx = ui.ctx().clone();
    let slide = |part: &str, to: f32| {
        crate::ui::motion::spring_to(&ctx, id.with(part), to, feel.response(), feel.ratio())
    };
    let target = cells[active.unwrap_or(0)];
    let pill = Rect::from_min_size(
        pos2(
            rect.left() + slide("x", target.left() - rect.left()),
            target.top(),
        ),
        vec2(slide("width", target.width()), target.height()),
    );
    let lift = crate::ui::motion::spring_to(&ctx, id.with("lift"), f32::from(held), 0.22, 0.8);
    let glassy = crate::ui::surfaces::is_glassy() && active.is_some();
    let lift = if glassy { lift.clamp(0.0, 1.0) } else { 0.0 };
    if !ui.is_rect_visible(rect) {
        return active != before;
    }

    let p = ui.painter();
    let (outer, inner) = (
        crate::ui::theme::control_radius(10),
        crate::ui::theme::control_radius(7),
    );
    p.rect_filled(rect, outer, crate::ui::theme::seg_track());
    if let Some(i) = hovered.filter(|i| Some(*i) != active && !held) {
        p.rect_filled(cells[i], inner, text_primary().gamma_multiply(0.05));
    }
    if active.is_some() {
        let still = 1.0 - lift;
        let shadow = egui::Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: crate::ui::surfaces::SHADOW.gamma_multiply(still),
        };
        p.add(shadow.as_shape(pill, inner));
        p.rect_filled(
            pill,
            inner,
            crate::ui::theme::seg_pill().gamma_multiply(still),
        );
    }
    for (i, (_, label)) in items.iter().enumerate() {
        let on = active == Some(i);
        let font = if on {
            bold.clone()
        } else {
            FontId::proportional(12.5)
        };
        let ink = if on { text_primary() } else { text_secondary() };
        let text = crate::ui::widgets::fit_text(ui, label, &font, cells[i].width() - 8.0);
        p.text(cells[i].center(), Align2::CENTER_CENTER, text, font, ink);
    }
    if let Some(i) = focused.filter(|_| crate::ui::theme::keyboard_leads()) {
        let ring = token_color(design_palette().focus_ring).gamma_multiply(0.85);
        p.rect_stroke(
            cells[i],
            inner,
            Stroke::new(2.0_f32, ring),
            egui::StrokeKind::Outside,
        );
    }
    if lift > 0.01 {
        let lens = pill.expand2(vec2(6.0, 5.0) * lift);
        p.add(crate::ui::surfaces::lens(
            p,
            lens,
            crate::ui::surfaces::Kind::Lens,
            lift,
        ));
    }
    active != before
}
