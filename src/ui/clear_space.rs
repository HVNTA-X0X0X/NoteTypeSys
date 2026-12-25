//! Finds places where nothing would be covered: no text, no buttons, nothing that can be clicked.

use egui::{Context, LayerId, Pos2, Rect, Shape, Vec2, pos2};

/// Everything on the screen that someone may want to read or press, except what is on `own`.
pub fn taken(ctx: &Context, own: LayerId) -> Vec<Rect> {
    let screen = ctx.content_rect();
    // Something this large is a place to put things on, not a thing.
    let large = screen.area() * 0.25;
    let mut out = Vec::new();
    ctx.viewport(|v| {
        for (layer, widgets) in v.prev_pass.widgets.layers() {
            if *layer == own {
                continue;
            }
            let pressed = widgets
                .iter()
                .filter(|w| w.enabled && w.sense.interactive());
            let seen = pressed.map(|w| w.interact_rect.intersect(screen));
            out.extend(seen.filter(|r| r.is_positive() && r.area() < large));
        }
    });
    let layers: Vec<LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| *l != own).collect());
    ctx.graphics(|g| {
        for list in layers.iter().filter_map(|l| g.get(*l)) {
            for clipped in list.all_entries() {
                texts(
                    &clipped.shape,
                    clipped.clip_rect.intersect(screen),
                    &mut out,
                );
            }
        }
    });
    out
}

fn texts(shape: &Shape, clip: Rect, out: &mut Vec<Rect>) {
    match shape {
        Shape::Vec(all) => all.iter().for_each(|s| texts(s, clip, out)),
        Shape::Text(text) => {
            let seen = text
                .galley
                .rect
                .translate(text.pos.to_vec2())
                .intersect(clip);
            if seen.is_positive() && text.opacity_factor > 0.05 {
                out.push(seen);
            }
        }
        _ => {}
    }
}

pub fn is_free(place: Rect, taken: &[Rect]) -> bool {
    !taken.iter().any(|t| t.intersects(place))
}

/// The free place of `size` nearest to `want` inside `area`, rather at a side than in the middle.
pub fn nearest(want: Pos2, size: Vec2, area: Rect, taken: &[Rect]) -> Option<Pos2> {
    const STEP: f32 = 20.0;
    let area = area.shrink2(size * 0.5);
    if !area.is_positive() {
        return None;
    }
    let want = area.clamp(want);
    if is_free(Rect::from_center_size(want, size), taken) {
        return Some(want);
    }
    let count = |side: f32| (side / STEP).ceil() as u32;
    let mut best = None;
    let mut cost = f32::MAX;
    for i in 0..=count(area.width()) {
        for j in 0..=count(area.height()) {
            let at = pos2(
                (area.left() + i as f32 * STEP).min(area.right()),
                (area.top() + j as f32 * STEP).min(area.bottom()),
            );
            let inwards = (at.x - area.left()).min(area.right() - at.x);
            let price = at.distance(want) + inwards;
            if price < cost && is_free(Rect::from_center_size(at, size), taken) {
                (best, cost) = (Some(at), price);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn it_moves_only_as_far_as_it_must() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let size = vec2(60.0, 60.0);
        let want = pos2(50.0, 560.0);
        assert_eq!(nearest(want, size, area, &[]), Some(want));
        let button = Rect::from_center_size(want, vec2(100.0, 30.0));
        let at = nearest(want, size, area, &[button]).unwrap();
        assert!(is_free(Rect::from_center_size(at, size), &[button]));
        assert!(at.distance(want) < 90.0 && at.x < 60.0, "{at:?}");
        assert_eq!(nearest(want, size, area, &[area]), None);
    }

    #[test]
    fn it_sees_text_and_buttons_but_not_the_page_they_are_on() {
        let ctx = Context::default();
        let own = LayerId::new(egui::Order::Middle, egui::Id::unique("own"));
        let mut found = Vec::new();
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let page = ui.max_rect();
                ui.interact(page, egui::Id::unique("page"), egui::Sense::click());
                let font = egui::FontId::proportional(14.0);
                let white = egui::Color32::WHITE;
                ui.painter().text(
                    pos2(300.0, 300.0),
                    egui::Align2::LEFT_TOP,
                    "Read me",
                    font,
                    white,
                );
                let _ = ui.put(
                    Rect::from_min_size(pos2(500.0, 20.0), vec2(80.0, 30.0)),
                    egui::Button::new("Go"),
                );
                found = taken(ui.ctx(), own);
            });
            out.textures_delta.clear();
        }
        assert!(!is_free(
            Rect::from_min_size(pos2(305.0, 303.0), vec2(5.0, 5.0)),
            &found
        ));
        assert!(!is_free(
            Rect::from_min_size(pos2(510.0, 30.0), vec2(5.0, 5.0)),
            &found
        ));
        assert!(is_free(
            Rect::from_min_size(pos2(100.0, 400.0), vec2(80.0, 80.0)),
            &found
        ));
    }
}
