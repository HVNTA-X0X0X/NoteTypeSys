//! NSM UI Kinetic Typography, Procedural Ambient Backdrops & Interactive Motion Primitives.
//!
//! Deeply interlaced with `super::paint_nsm_surface`, `super::paint_nsm_focus_ring`,
//! `super::StackBuf`, and closed-form springs with zero `format!()` heap churn.

use egui::{Color32, CornerRadius, Frame, Id, Margin, RichText, Sense, Stroke, Ui, vec2};

use super::StackBuf;
use crate::ui::theme::{border_subtle, design_palette, mono_family, text_muted, token_color};

pub fn streak_badge(ui: &mut Ui, days: u32) {
    use std::fmt::Write as _;
    let pal = design_palette();
    let col = if days > 0 {
        token_color(pal.warning)
    } else {
        text_muted()
    };
    let mut sbuf = StackBuf::<20>::new();
    let _ = write!(sbuf, "{days}d streak");
    Frame::new()
        .fill(col.gamma_multiply(0.14))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 2))
        .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.32)))
        .show(ui, |ui| {
            ui.label(
                RichText::new(sbuf.as_str())
                    .size(11.5)
                    .family(mono_family())
                    .color(col),
            );
        });
}

/// Crisp spring scale-pop entrance (`0.95 -> 1.0`) for NSM modals, sheets, and QuickLook.
/// Auto-sleeps cleanly to 0% CPU after settle and respects Reduce Motion.
pub fn modal_pop_in(ctx: &egui::Context, layer_id: egui::LayerId, id: Id, anchor: egui::Pos2) {
    crate::ui::motion::pop_layer(ctx, layer_id, id.with("nsm_pop"), anchor, 0.95);
}

/// Smooth section-switch fade factor (`0.0..=1.0`) that automatically resets whenever `section_key`
/// changes (e.g., switching Knowledge tabs or Library sections) and sleeps at `1.0`.
pub fn section_fade_alpha(ctx: &egui::Context, id: Id, section_key: u64) -> f32 {
    if crate::ui::motion::reduced(ctx) {
        return 1.0;
    }
    let key_id = id.with("nsm_sec_key");
    let anim_id = id.with("nsm_sec_fade");
    let prev = ctx.data(|d| d.get_temp::<u64>(key_id));
    if prev != Some(section_key) {
        ctx.data_mut(|d| {
            d.insert_temp(key_id, section_key);
            d.remove::<f32>(anim_id);
        });
    }
    crate::ui::motion::enter_progress(ctx, anim_id).clamp(0.15, 1.0)
}

/// Interactive NSM checkbox with animated SVG-style drawn checkmark (`paint_drawn_checkmark`)
/// and spring fill transition.
pub fn animated_check_button(ui: &mut Ui, id: Id, checked: &mut bool, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let mut toggled = false;
    if resp.clicked() {
        *checked = !*checked;
        toggled = true;
    }
    let t = crate::ui::motion::spring_spec_to(
        ui.ctx(),
        id.with("nsm_chk"),
        if *checked { 1.0 } else { 0.0 },
        crate::ui::motion::SpringSpec::new(0.18, 0.08),
    )
    .clamp(0.0, 1.0);
    let p = ui.painter();
    let fill = if t > 0.02 {
        accent.gamma_multiply(0.15 + 0.85 * t)
    } else if resp.hovered() {
        accent.gamma_multiply(0.12)
    } else {
        Color32::TRANSPARENT
    };
    let border = if t > 0.05 || resp.hovered() {
        accent
    } else {
        border_subtle()
    };
    p.rect_filled(rect, CornerRadius::same(4), fill);
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.3_f32, border),
        egui::StrokeKind::Inside,
    );
    if t > 0.05 {
        crate::ui::motion::paint_drawn_checkmark(
            p,
            rect.center(),
            rect.width() * 0.72,
            t,
            Color32::WHITE,
            1.8,
        );
    }
    toggled
}
