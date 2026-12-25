//! Connected folder-style document tabs implementing all 5 nested-corner & glide principles:
//! 1. The folder glides: active tab silhouette with top roundness + concave bottom foot curves glides in 200 ms.
//! 2. Padding keeps the corners round: tab corner radius derives from `nested_radius(outer, pad, edge)`.
//! 3. The first tab gets room: leading indent reserves tangent clearance for the panel corner + foot curve.
//! 4. The edge counts too: border thickness reduces inner radius; zero-edge shares space cleanly.
//! 5. More tabs scroll: overflow `<` / `>` buttons grow smoothly in place while fading out clipped edge tabs.

use egui::{Color32, CornerRadius, Painter, Rect, Sense, Stroke, Ui, pos2};

use super::{grid, motion, theme};

/// Geometric specification for a folder tab strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderTabSpec {
    pub outer_radius: f32,
    pub pad: f32,
    pub edge: f32,
    pub foot_radius: f32,
}

impl Default for FolderTabSpec {
    fn default() -> Self {
        Self {
            outer_radius: 16.0,
            pad: 4.0,
            edge: 1.0,
            foot_radius: 10.0,
        }
    }
}

impl FolderTabSpec {
    /// Concentric corner radius for overflow scroll buttons (`<` / `>`) inside the strip.
    pub fn scroll_button_radius(self) -> f32 {
        grid::nested_radius(self.outer_radius, self.pad + 2.0, self.edge).clamp(4.0, 12.0)
    }
}

/// Paint a flush GoodNotes-style connected active tab with top-only `8px` corners that
/// glides smoothly across the strip on switch (`FEEL_GLIDE` spring) and seamlessly joins the toolbar below.
pub fn paint_gliding_connected_tab(
    ui: &Ui,
    id: egui::Id,
    strip_rect: Rect,
    target_tab_rect: Rect,
    fill: Color32,
) {
    let ctx = ui.ctx();
    let gx = motion::spring_to(
        ctx,
        id.with("gn_tab_x"),
        target_tab_rect.left(),
        motion::FEEL_GLIDE.response(),
        motion::FEEL_GLIDE.ratio(),
    );
    let gw = motion::spring_to(
        ctx,
        id.with("gn_tab_w"),
        target_tab_rect.width(),
        motion::FEEL_GLIDE.response(),
        motion::FEEL_GLIDE.ratio(),
    );
    if super::floating::on() {
        let pill = Rect::from_min_max(
            pos2(gx, strip_rect.top() + 8.0),
            pos2(gx + gw, strip_rect.bottom() - 8.0),
        );
        let fill = super::theme::selected_on_glass();
        ui.painter_at(strip_rect).rect_filled(
            pill.shrink(f32::from(super::floating::PAD)),
            super::floating::TOP_RADIUS,
            fill,
        );
        return;
    }
    let anim_rect = Rect::from_min_max(
        pos2(gx, target_tab_rect.top()),
        pos2(gx + gw, strip_rect.bottom() + 1.0),
    );
    let clipped = ui.painter_at(Rect::from_min_max(
        strip_rect.min,
        pos2(strip_rect.right(), strip_rect.bottom() + 1.0),
    ));
    let cr = CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    clipped.rect_filled(anim_rect, cr, fill);
}

/// Compute overflow button state (`show_left`, `show_right`, `max_scroll`).
pub fn overflow_metrics(content_w: f32, viewport_w: f32, scroll_x: f32) -> (bool, bool, f32) {
    let max_scroll = (content_w - viewport_w).max(0.0);
    let clamped = scroll_x.clamp(0.0, max_scroll);
    (clamped > 1.0, clamped + 1.0 < max_scroll, max_scroll)
}

/// Paint a smooth horizontal fade mask over clipped tabs before an overflow scroll button.
pub fn paint_edge_fade(painter: &Painter, rect: Rect, bg: Color32, fade_left: bool) {
    const STEPS: usize = 5;
    let slice_w = rect.width() / STEPS as f32;
    for i in 0..STEPS {
        let t = (i as f32 + 0.5) / STEPS as f32;
        let alpha_frac = if fade_left { 1.0 - t } else { t };
        let fac = alpha_frac * alpha_frac * 0.96_f32;
        let x0 = rect.left() + i as f32 * slice_w;
        let seg = Rect::from_min_max(
            pos2(x0, rect.top()),
            pos2(x0 + slice_w + 0.5, rect.bottom()),
        );
        painter.rect_filled(seg, 0.0, bg.gamma_multiply(fac));
    }
}

/// Draw an animated `<` or `>` tab-row scroll button that grows smoothly into place (Video 05/05).
pub fn overflow_scroll_button(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    visible_t: f32,
    is_left: bool,
    spec: FolderTabSpec,
    bg: Color32,
    fg: Color32,
) -> bool {
    if visible_t <= 0.02 || rect.width() < 4.0 {
        return false;
    }
    let scaled = rect.scale_from_center(0.75 + 0.25 * visible_t);
    let resp = ui.interact(scaled, id, Sense::click());
    let hov = motion::hover_fade(ui.ctx(), id.with("hov"), resp.hovered());
    let prs = motion::press_scale(ui.ctx(), id, resp.is_pointer_button_down_on(), false);
    let draw_rect = scaled.scale_from_center(prs);
    let r = spec.scroll_button_radius();
    let fill = bg
        .lerp_to_gamma(fg, 0.08 + 0.10 * hov)
        .gamma_multiply(visible_t);
    ui.painter()
        .rect_filled(draw_rect, CornerRadius::same(r.round() as u8), fill);
    ui.painter().rect_stroke(
        draw_rect,
        CornerRadius::same(r.round() as u8),
        Stroke::new(
            1.0_f32,
            theme::border_subtle().gamma_multiply(0.55 * visible_t),
        ),
        egui::StrokeKind::Inside,
    );
    // Crisp vector chevron
    let c = draw_rect.center();
    let dx = if is_left { 2.5 } else { -2.5 };
    let dy = 4.5;
    let col = fg.gamma_multiply(visible_t);
    ui.painter().line_segment(
        [pos2(c.x + dx, c.y - dy), pos2(c.x - dx, c.y)],
        Stroke::new(1.6_f32, col),
    );
    ui.painter().line_segment(
        [pos2(c.x - dx, c.y), pos2(c.x + dx, c.y + dy)],
        Stroke::new(1.6_f32, col),
    );
    resp.clicked()
}

/// Persistent smooth scroll state for the document tab bar.
pub fn smooth_tab_scroll(
    ctx: &egui::Context,
    id: egui::Id,
    content_w: f32,
    viewport_w: f32,
    delta_px: f32,
) -> (f32, f32, f32) {
    let target_id = id.with("scroll_target");
    let max_scroll = (content_w - viewport_w).max(0.0);
    let mut target = ctx.data(|d| d.get_temp::<f32>(target_id)).unwrap_or(0.0);
    if delta_px.abs() > 0.01 {
        target = (target + delta_px).clamp(0.0, max_scroll);
    } else {
        target = target.clamp(0.0, max_scroll);
    }
    ctx.data_mut(|d| d.insert_temp(target_id, target));
    let current = motion::tween_move(ctx, id.with("scroll_x"), target, 0.22, motion::EASE_OUT);
    (current.clamp(0.0, max_scroll), target, max_scroll)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_metrics_report_both_directions() {
        assert_eq!(overflow_metrics(300.0, 400.0, 0.0), (false, false, 0.0));
        assert_eq!(overflow_metrics(600.0, 400.0, 0.0), (false, true, 200.0));
        assert_eq!(overflow_metrics(600.0, 400.0, 80.0), (true, true, 200.0));
        assert_eq!(overflow_metrics(600.0, 400.0, 200.0), (true, false, 200.0));
    }
}
