//! The floating layer of the Liquid Glass look: bars and sidebars that lie on top of the content.
//!
//! In the standard look a bar is a strip that ends where the content begins, and everything in here
//! draws just that. With Liquid Glass the same bar keeps its place in the layout, but it is painted
//! on a layer of its own: its buttons sit in glass capsules, and the content goes on under them up to
//! the edge of the window, out of focus where it meets the bar.

use std::ops::Range;

use egui::scroll_area::ScrollAreaOutput;
use egui::{
    Color32, Frame, Id, Margin, Order, Rect, ScrollArea, Shape, Stroke, Ui, UiBuilder, vec2,
};

use super::surfaces::{self, Elevation};
use crate::engine::glass::{self, Recipe};

/// Between a floating sidebar and the edges of the window.
pub const INSET: f32 = 8.0;
/// The corners of a floating sidebar.
pub const PANEL_RADIUS: f32 = 18.0;
/// How tall a bar is, the buttons on it, and what lies between a button and the edge of its bar.
/// Everything that floats keeps to these, and lies [`INSET`] from the window and from each other.
pub const BAR: f32 = 44.0;
pub const BUTTON: f32 = 36.0;
pub const PAD: i8 = 4;
/// The row at the top of the window: the window's own buttons, tabs, titles. Everything in it is
/// centred on one line.
pub const TOP: f32 = 52.0;
/// The capsules in it. Their buttons are 28 points, which leaves the usual [`PAD`] around them.
pub const TOP_CAPSULE: f32 = 36.0;
/// The corners of what is chosen in them, concentric with theirs.
pub const TOP_RADIUS: u8 = 14;
/// How far below the bars the content comes into focus.
const SCROLL_EDGE: f32 = 28.0;

/// True while bars float as glass.
pub fn on() -> bool {
    surfaces::is_glassy()
        && crate::appearance::material().0 != crate::appearance::Material::Standard
}

/// A bar across the top. `fill` is its colour in the standard look.
pub fn top_bar(
    ui: &mut Ui,
    id: &'static str,
    height: f32,
    (fill, line): (Color32, Stroke),
    margin: Margin,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let panel = egui::Panel::top(id)
        .show_separator_line(false)
        .exact_size(height);
    if !on() {
        let frame = Frame::new().fill(fill).stroke(line).inner_margin(margin);
        return panel.frame(frame).show(ui, add).response.rect;
    }
    let rect = panel.frame(Frame::NONE).show(ui, |_| {}).response.rect;
    let above_all = Id::unique((id, "above"));
    raise(ui, above_all);
    above(ui, above_all, rect, |ui| {
        let inside = UiBuilder::new().max_rect(rect - margin);
        ui.scope_builder(inside, |ui| {
            super::theme::on_glass(ui, |ui| super::theme::on_bar(ui, add));
        });
    });
    rect
}

/// Draws on a layer above the content but below every menu, from `rect` on. Returns how much of it
/// was used.
fn above(ui: &Ui, id: Id, rect: Rect, add: impl FnOnce(&mut Ui)) -> Rect {
    let opacity = ui.opacity();
    let mirrored = ui.is_mirrored();
    let shown = egui::Area::new(id)
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .default_size(rect.size())
        .constrain(false)
        .movable(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            ui.multiply_opacity(opacity);
            ui.set_width(rect.width());
            ui.mirror(mirrored);
            // Shadows reach beyond the bar.
            ui.set_clip_rect(rect.expand(24.0));
            add(ui);
        });
    shown.response.rect
}

/// Draws the window's own buttons at `rect`, above everything else that floats.
pub fn on_top(ui: &Ui, id: &'static str, rect: Rect, add: impl FnOnce(&mut Ui)) {
    let id = Id::unique(id);
    raise(ui, id);
    above(ui, id, rect, |ui| {
        ui.set_height(rect.height());
        add(ui);
    });
}

/// Keeps the bars of the window above what a page puts at its top, whichever came first.
fn raise(ui: &Ui, id: Id) {
    ui.ctx().move_to_top(egui::LayerId::new(Order::Middle, id));
}

/// Where content slides under the bars that end at `bottom`, it goes out of focus. Call it before
/// the bars, so that it lies under them.
pub fn scroll_edge(ui: &Ui, id: &'static str, across: egui::Rangef, bottom: f32, page: Color32) {
    if !on() {
        return;
    }
    let top = ui.ctx().content_rect().top();
    let rect = Rect::from_x_y_ranges(across, top..=bottom + SCROLL_EDGE);
    above(ui, Id::unique((id, "scroll edge")), rect, |ui| {
        let shape = edge(ui, rect, page);
        ui.painter().add(shape);
        ui.set_height(1.0);
    });
}

fn edge(ui: &Ui, rect: Rect, page: Color32) -> Shape {
    let page = egui::Rgba::from(page.to_opaque());
    let gray = (page.r() * 0.2126 + page.g() * 0.7152 + page.b() * 0.0722).powf(1.0 / 2.2);
    let fade = SCROLL_EDGE + (0.5 * (rect.height() - SCROLL_EDGE)).min(32.0);
    glass::shape(rect, 0.0, Recipe::scroll_edge(fade, gray), ui.opacity())
}

/// What stays at the top of a page while its content scrolls below: a title, a row of buttons.
/// `page` is the colour of the page.
pub fn header(ui: &mut Ui, id: &'static str, page: Color32, add: impl FnOnce(&mut Ui)) {
    if !on() {
        add(ui);
        return;
    }
    let all = ui.available_rect_before_wrap();
    let across = ui.max_rect().x_range();
    let top = ui.ctx().content_rect().top();
    let used = above(ui, Id::unique((id, "header")), all, |ui| {
        ui.set_clip_rect(ui.ctx().content_rect());
        super::chrome::drag_top_row(ui);
        let slot = ui.painter().add(Shape::Noop);
        super::theme::on_glass(ui, |ui| super::theme::on_bar(ui, add));
        let end = ui.min_rect().bottom();
        let rect = Rect::from_x_y_ranges(across.expand(26.0), top..=end + SCROLL_EDGE);
        let shape = edge(ui, rect, page);
        ui.painter().set(slot, shape);
    });
    ui.allocate_space(vec2(all.width(), used.height()));
}

/// Shows `area`, and lets its content go on under the bars above it. The content starts at the same
/// place as it would without them.
pub fn scroll<R>(
    ui: &mut Ui,
    area: ScrollArea,
    add: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    if !on() {
        return area.show(ui, add);
    }
    under_bars(ui, area, None, |area, ui, inset| {
        area.show(ui, |ui| {
            let gap = std::mem::take(&mut ui.spacing_mut().item_spacing.y);
            ui.allocate_space(vec2(1.0, inset));
            ui.spacing_mut().item_spacing.y = gap;
            add(ui)
        })
    })
}

/// Like [`scroll`], no taller than `max_height`, for `total` rows that are all `height` tall.
pub fn scroll_rows<R>(
    ui: &mut Ui,
    area: ScrollArea,
    max_height: Option<f32>,
    (height, total): (f32, usize),
    add: impl FnOnce(&mut Ui, Range<usize>) -> R,
) -> ScrollAreaOutput<R> {
    if !on() {
        let area = area.max_height(max_height.unwrap_or(f32::INFINITY));
        return area.show_rows(ui, height, total, add);
    }
    let pitch = height + ui.spacing().item_spacing.y;
    under_bars(ui, area, max_height, |area, ui, inset| {
        area.show_viewport(ui, |ui, seen| {
            ui.set_height((inset + pitch * total as f32).max(0.0));
            let row = |y: f32| ((y - inset) / pitch).max(0.0);
            let first = (row(seen.min.y).floor() as usize).min(total);
            let last = (row(seen.max.y).ceil() as usize + 1).min(total);
            let from = ui.max_rect().top() + inset;
            let rows = Rect::from_x_y_ranges(
                ui.max_rect().x_range(),
                from + first as f32 * pitch..=from + last as f32 * pitch,
            );
            ui.scope_builder(UiBuilder::new().max_rect(rows), |ui| {
                ui.skip_ahead_auto_ids(first);
                add(ui, first..last)
            })
            .inner
        })
    })
}

fn under_bars<R>(
    ui: &mut Ui,
    area: ScrollArea,
    max_height: Option<f32>,
    show: impl FnOnce(ScrollArea, &mut Ui, f32) -> ScrollAreaOutput<R>,
) -> ScrollAreaOutput<R> {
    let mut room = ui.available_rect_before_wrap();
    if let Some(h) = max_height {
        room.set_height(h);
    }
    let window = ui.ctx().content_rect();
    let mut tall = room;
    tall.min.y = window.top();
    let mut child = ui.new_child(UiBuilder::new().max_rect(tall));
    child.set_clip_rect(
        tall.with_max_x(tall.max.x + 24.0)
            .with_min_x(tall.min.x - 24.0),
    );
    let out = show(
        area.scroll_bar_rect(room),
        &mut child,
        room.top() - tall.top(),
    );
    ui.allocate_rect(room, egui::Sense::hover());
    out
}

/// Buttons that belong together share one capsule. It is `height` tall, and `margin`
/// lies between them and its ends.
pub fn capsule<R>(ui: &mut Ui, height: f32, margin: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let slot = ui.painter().add(Shape::Noop);
    let inner = ui.scope(add);
    let rect = inner.response.rect;
    if on() && rect.width() > 1.0 {
        let size = vec2(rect.width() + 2.0 * margin, height);
        ui.painter()
            .set(slot, shape(ui, Rect::from_center_size(rect.center(), size)));
    }
    inner.inner
}

/// What to leave free on the right of a row that starts at `top`, for the window's own buttons.
pub fn window_buttons(ui: &Ui, top: f32) -> f32 {
    let beside = on() && top < ui.ctx().content_rect().top() + 0.5 * TOP;
    if beside && super::chrome::fullscreen_chrome_revealed(ui.ctx()) {
        4.0 * 46.0 + 8.0
    } else {
        0.0
    }
}

/// Between the bars at the top and what floats below them.
pub fn below_bars() -> f32 {
    if on() { 0.0 } else { INSET }
}

/// The glass of a capsule at `rect`.
pub fn shape(ui: &Ui, rect: Rect) -> Shape {
    let dark = super::theme::is_dark();
    surfaces::layers(
        ui.painter(),
        rect,
        rect.height() * 0.5,
        dark,
        Elevation::Pill,
    )
}

/// The panel a sidebar at `rect` lies on, and what is in it. `fill` is its colour in the standard look.
pub fn sidebar(
    ui: &mut Ui,
    id: &'static str,
    (rect, left): (Rect, bool),
    fill: Color32,
    margin: Margin,
    add: impl FnOnce(&mut Ui),
) {
    if !on() {
        ui.painter().rect_filled(rect, 0.0, fill);
        ui.scope_builder(UiBuilder::new().max_rect(rect - margin), |ui| {
            super::dir::mirror(ui);
            add(ui);
        });
        return;
    }
    // The gap to the content is the content's own.
    let mut panel = rect.shrink(INSET);
    // The bars above it keep their own distance.
    let topmost = rect.top() < ui.ctx().content_rect().top() + INSET;
    if !topmost {
        panel.min.y = rect.min.y;
    }
    if left {
        panel.max.x = rect.max.x;
    } else {
        panel.min.x = rect.min.x;
    }
    let above_all = Id::unique((id, "above"));
    raise(ui, above_all);
    above(ui, above_all, rect, |ui| {
        let dark = super::theme::is_dark();
        let glass = surfaces::layers(ui.painter(), panel, PANEL_RADIUS, dark, Elevation::Pill);
        ui.painter().add(glass);
        // Its contents lie as far from its edges as is right for its corners.
        let mut inside = panel.shrink(12.0);
        if topmost {
            // Its first row is 32 points tall, and in line with the top row of the window.
            inside.min.y = rect.min.y + 0.5 * (TOP - 32.0);
            if !left {
                // On this side the window's own buttons lie above it.
                inside.min.y += TOP;
            }
        }
        if margin.bottom == 0 {
            inside.max.y = panel.max.y;
        }
        ui.scope_builder(UiBuilder::new().max_rect(inside), |ui| {
            ui.set_clip_rect(panel);
            super::dir::mirror(ui);
            super::theme::on_glass(ui, add);
        });
    });
    ui.allocate_rect(rect, egui::Sense::hover());
}
