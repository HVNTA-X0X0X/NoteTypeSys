//! The curve tool: click or tap to place points, and one smooth line runs through all of them.
//! Enter or a second tap on the last point finishes, a tap on the first point closes the curve,
//! Backspace takes the last point back and Escape drops the curve.

use egui::{Pos2, Rect};

use crate::model::document::Page;
use crate::model::ink::{ShapeKind, VectorShape};
use crate::ui::state::{ActiveTool, NoteSysApp, SplineDraft, ToolConfig};

/// How near a tap must land to count as "on" an existing point.
const SAME_POINT_MM: f32 = 1.6;

fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= SAME_POINT_MM
}

/// What a tap does to the points placed so far. True when the curve is complete.
fn tap(points: &mut Vec<(f32, f32)>, at: (f32, f32)) -> bool {
    if points.last().is_some_and(|&p| near(p, at)) {
        return points.len() >= 2;
    }
    if points.len() >= 3 && near(points[0], at) {
        points.push(points[0]);
        return true;
    }
    points.push(at);
    false
}

fn shape(tools: &ToolConfig, points: Vec<(f32, f32)>) -> VectorShape {
    let color = tools.active_pen_color();
    VectorShape::simple(
        ShapeKind::Spline,
        points,
        color,
        tools.shape_fill.then(|| color.with_alpha(48)),
        tools.active_pen_width(),
    )
}

pub(super) fn place_point(app: &mut NoteSysApp, tab_idx: usize, page_idx: usize, at: (f32, f32)) {
    let page_id = app.open_docs[tab_idx].notebook.pages[page_idx].id;
    if app
        .tools
        .spline
        .as_ref()
        .is_some_and(|d| d.page_id != page_id)
    {
        finish(app);
    }
    let draft = app.tools.spline.get_or_insert_with(|| SplineDraft {
        page_id,
        points: Vec::new(),
    });
    let done = tap(&mut draft.points, at);
    if draft.points.len() == 1 {
        app.notify("Click to add points, Enter to finish");
    }
    if done {
        finish(app);
    }
}

/// Put the curve on its page.
fn finish(app: &mut NoteSysApp) {
    let Some(draft) = app.tools.spline.take() else {
        return;
    };
    if draft.points.len() < 2 {
        return;
    }
    let mut shape = shape(&app.tools, draft.points);
    shape.dash = app.shape_style.dash;
    shape.hatch = app.shape_style.hatch;
    shape.start_arrow = app.shape_style.start_arrow;
    shape.end_arrow = app.shape_style.end_arrow;
    shape.opacity = app.shape_style.opacity;
    for doc in &mut app.open_docs {
        if let Some(i) = doc
            .notebook
            .pages
            .iter()
            .position(|p| p.id == draft.page_id)
        {
            shape.layer_id = doc.notebook.active_layer_id;
            doc.push_undo_snapshot(i);
            doc.notebook.pages[i].shapes.push(shape);
            return;
        }
    }
}

/// Keys for the curve being placed; switching to another tool finishes it.
pub(super) fn keep_or_finish(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(draft) = &mut app.tools.spline else {
        return;
    };
    let placing =
        app.tools.active_tool == ActiveTool::Shapes && app.tools.shape_kind == ShapeKind::Spline;
    let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    if !placing || pressed(egui::Key::Enter) {
        finish(app);
    } else if pressed(egui::Key::Escape) {
        app.tools.spline = None;
    } else if pressed(egui::Key::Backspace) {
        draft.points.pop();
        if draft.points.is_empty() {
            app.tools.spline = None;
        }
    }
}

/// The curve so far, on to the pointer, with its points marked.
pub(super) fn paint_draft(
    painter: &egui::Painter,
    tools: &ToolConfig,
    page: &Page,
    page_rect: Rect,
    px_per_mm: f32,
    pointer: Option<Pos2>,
) {
    let Some(draft) = tools.spline.as_ref().filter(|d| d.page_id == page.id) else {
        return;
    };
    let mut points = draft.points.clone();
    if let Some(p) = pointer.filter(|p| page_rect.contains(*p)) {
        let at = (p - page_rect.min) / px_per_mm;
        tap(&mut points, (at.x, at.y));
    }
    let origin = page_rect.left_top();
    super::paper::paint_vector_shape(painter, &shape(tools, points), origin, px_per_mm, false);
    for &(x, y) in &draft.points {
        let at = origin + egui::vec2(x, y) * px_per_mm;
        painter.circle(
            at,
            4.0,
            egui::Color32::WHITE,
            egui::Stroke::new(1.5, crate::ui::theme::accent_color()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_place_finish_and_close_a_curve() {
        let mut open = Vec::new();
        assert!(!tap(&mut open, (10.0, 10.0)));
        assert!(!tap(&mut open, (10.2, 10.1)), "one point is not a curve");
        assert!(!tap(&mut open, (30.0, 10.0)));
        assert!(tap(&mut open, (30.3, 10.2)), "a double tap finishes");
        assert_eq!(open.len(), 2);

        let mut ring = vec![(10.0, 10.0), (30.0, 10.0), (30.0, 30.0)];
        assert!(tap(&mut ring, (10.5, 9.8)));
        assert_eq!(ring.first(), ring.last());
        assert!(crate::model::shapes::spline_is_closed(&ring));
    }
}
