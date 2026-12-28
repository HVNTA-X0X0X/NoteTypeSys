//! A button that shows how far its work is: it fills up from the left, and pressing it stops.

use egui::{Align2, CursorIcon, FontId, Id, Rect, Response, Sense, Ui, vec2};

use super::motion;
use super::theme::{accent_color, fill_control, on_accent, semibold_family, text_primary};

/// `done` is `None` while it is not known how much there is to do.
pub fn show(ui: &mut Ui, id: Id, done: Option<f32>, text: &str, stopping: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(220.0, 34.0), Sense::hover());
    let sense = if stopping {
        Sense::hover()
    } else {
        Sense::click()
    };
    let r = ui.interact(rect, id, sense);
    let ctx = ui.ctx().clone();
    let at = motion::spring_to(&ctx, id.with("fill"), done.unwrap_or(0.0), 0.35, 1.0);
    let stop = r.hovered() || r.has_focus();
    let label = match (stopping, stop) {
        (true, _) => crate::i18n::say("Stopping\u{2026}"),
        (_, true) => crate::i18n::say("Stop"),
        _ => text,
    };
    let round = rect.height() * 0.5;
    let font = FontId::new(13.0, semibold_family());
    let p = ui.painter();
    p.rect_filled(rect, round, fill_control());
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font.clone(),
        text_primary(),
    );
    let full = if done.is_some() {
        Rect::from_min_size(
            rect.min,
            vec2(rect.width() * at.clamp(0.0, 1.0), rect.height()),
        )
    } else {
        // Nothing to count yet: a light that runs through.
        let t = if motion::reduced(&ctx) {
            0.5
        } else {
            (ctx.time() * 0.8).fract() as f32
        };
        let wide = rect.width() * 0.35;
        let left = rect.left() - wide + t * (rect.width() + wide);
        Rect::from_min_size(egui::pos2(left, rect.top()), vec2(wide, rect.height()))
    };
    // The same button once more in colour, seen only as far as the work has come.
    let p = p.with_clip_rect(full.intersect(rect).intersect(ui.clip_rect()));
    p.rect_filled(rect, round, accent_color());
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        on_accent(),
    );
    if r.hovered() && !stopping {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            !stopping,
            crate::i18n::fill("{text}. Stop", &[&text]),
        )
    });
    r
}
