//! Text boxes and shapes on a page: drawn at their own place, moved and resized by dragging.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};

use crate::engine::wordcraft::{FloatShape, Floating};
use crate::i18n::say;
use crate::ui::theme::accent_color;

#[derive(Default)]
pub struct Outcome {
    /// It is about to change, so this is the moment to keep the old state for undo.
    pub before: bool,
    pub changed: bool,
    pub delete: bool,
}

const COLORS: [(&str, u32); 7] = [
    ("None", 0),
    ("White", 0xFFFF_FFFF),
    ("Black", 0xFF33_3333),
    ("Red", 0xFFD9_3A3A),
    ("Yellow", 0xFFFF_E58A),
    ("Green", 0xFFB7_E4B0),
    ("Blue", 0xFF4A_7FD6),
];

fn of(color: u32) -> Color32 {
    if color == 0 {
        return Color32::TRANSPARENT;
    }
    Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

fn draw(ui: &Ui, f: &Floating, r: Rect) {
    let painter = ui.painter();
    let line = Stroke::new(1.2_f32, of(f.line));
    let fill = of(f.fill);
    match f.shape {
        FloatShape::Line | FloatShape::Arrow => {
            let (a, b) = (r.min, r.max);
            let line = Stroke::new(1.6_f32, of(if f.line == 0 { 0xFF33_3333 } else { f.line }));
            painter.line_segment([a, b], line);
            if f.shape == FloatShape::Arrow {
                let d = (b - a).normalized();
                let n = vec2(-d.y, d.x);
                let base = b - d * 11.0;
                let head = vec![b, base + n * 5.0, base - n * 5.0];
                painter.add(egui::Shape::convex_polygon(head, line.color, Stroke::NONE));
            }
        }
        FloatShape::Ellipse => {
            painter.add(egui::epaint::EllipseShape {
                center: r.center(),
                radius: r.size() / 2.0,
                fill,
                stroke: line,
                angle: 0.0,
            });
        }
        _ => {
            let round = if f.shape == FloatShape::Rounded {
                10
            } else {
                0
            };
            painter.rect(r, round, fill, line, egui::StrokeKind::Inside);
        }
    }
}

fn colors(ui: &mut Ui, name: &str, value: &mut u32, out: &mut Outcome) {
    ui.menu_button(say(name), |ui| {
        for (label, color) in COLORS {
            if ui.selectable_label(*value == color, say(label)).clicked() {
                *value = color;
                (out.before, out.changed) = (true, true);
                ui.close();
            }
        }
    });
}

fn menu(ui: &mut Ui, f: &mut Floating, out: &mut Outcome) {
    colors(ui, "Fill", &mut f.fill, out);
    colors(ui, "Outline", &mut f.line, out);
    if ui
        .selectable_label(f.behind, say("Behind the text"))
        .clicked()
    {
        f.behind = !f.behind;
        (out.before, out.changed) = (true, true);
        ui.close();
    }
    if ui.button(say("Delete")).clicked() {
        (out.before, out.delete) = (true, true);
        ui.close();
    }
}

/// `origin` is the top left of the paper and `scale` the points that one millimetre takes.
pub fn show(
    ui: &mut Ui,
    origin: Pos2,
    scale: f32,
    f: &mut Floating,
    read_only: bool,
    ink: Color32,
) -> Outcome {
    let mut out = Outcome::default();
    let flat = !f.shape.holds_text();
    let rect = Rect::from_min_size(
        origin + vec2(f.x_mm, f.y_mm) * scale,
        vec2(f.w_mm, f.h_mm) * scale,
    );
    draw(ui, f, rect);
    let id = egui::Id::unique(("floating", f.id));
    // A flat line has no height to take hold of.
    let hold = rect.expand2(vec2(0.0, if rect.height() < 12.0 { 6.0 } else { 0.0 }));
    let body = (!read_only).then(|| ui.interact(hold, id, Sense::click_and_drag()));
    let mut typing = None;
    if f.shape.holds_text() {
        let inner = rect.shrink2(vec2(7.0, 5.0));
        let size = (11.0 * scale / 2.6).clamp(8.0, 30.0);
        // Words on a dark ground are white.
        let dark = f.fill != 0 && of(f.fill).intensity() < 0.45;
        let ink = if dark { Color32::WHITE } else { ink };
        if read_only {
            let at = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            let font = egui::FontId::proportional(size);
            let galley = at.layout(f.text.clone(), font, ink, inner.width());
            at.galley(inner.min, galley, ink);
        } else if inner.width() > 8.0 && inner.height() > 8.0 {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            let edit = egui::TextEdit::multiline(&mut f.text)
                .id(id.with("text"))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(egui::FontId::proportional(size))
                .text_color(ink)
                .desired_width(inner.width())
                .desired_rows(1)
                .show(&mut child);
            out.before |= edit.response.gained_focus();
            out.changed |= edit.response.changed();
            typing = Some(edit.response);
        }
    }
    let Some(body) = body else {
        return out;
    };
    let grip_at = rect.max;
    let grip = ui.interact(
        Rect::from_center_size(grip_at, Vec2::splat(14.0)),
        id.with("size"),
        Sense::drag(),
    );
    let lit = body.hovered()
        || body.dragged()
        || grip.hovered()
        || grip.dragged()
        || typing
            .as_ref()
            .is_some_and(|r| r.has_focus() || r.hovered());
    if lit {
        if !flat {
            let line = Stroke::new(1.0_f32, accent_color());
            ui.painter()
                .rect_stroke(rect.expand(1.0), 2.0, line, egui::StrokeKind::Outside);
        }
        ui.painter().circle(
            grip_at,
            4.5,
            Color32::WHITE,
            Stroke::new(1.5_f32, accent_color()),
        );
    }
    out.before |= body.drag_started() || grip.drag_started();
    if body.dragged() {
        let by = body.drag_delta() / scale;
        f.x_mm = (f.x_mm + by.x).clamp(0.0, 420.0);
        f.y_mm = (f.y_mm + by.y).clamp(0.0, 420.0);
        out.changed = true;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if grip.dragged() {
        let by = grip.drag_delta() / scale;
        f.w_mm = (f.w_mm + by.x).clamp(5.0, 420.0);
        f.h_mm = (f.h_mm + by.y).clamp(if flat { 0.0 } else { 5.0 }, 420.0);
        out.changed = true;
    }
    if grip.hovered() || grip.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    }
    body.context_menu(|ui| menu(ui, f, &mut out));
    if let Some(r) = typing {
        r.context_menu(|ui| menu(ui, f, &mut out));
    }
    out
}
