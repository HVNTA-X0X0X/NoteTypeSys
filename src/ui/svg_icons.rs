//! The icons: one SVG each in `assets/icons`, drawn once per size into a shared texture as a white
//! mask that takes any colour.

use std::cell::RefCell;

use egui::{
    Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureId, TextureOptions, Vec2,
};
use resvg::{tiny_skia, usvg};
use rustc_hash::FxHashMap;

// `icon_svg(slug) -> Option<&'static str>`, made by build.rs.
include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// Line width of the selected tool's icon in percent of the usual, as in GoodNotes.
pub const ACTIVE_WEIGHT: u16 = 124;

const SIDE: usize = 1024;
const GAP: usize = 2;
const LARGEST: u32 = 256;

/// The slug, the size in pixels and the line width in percent.
type Key = (&'static str, u32, u16);

#[derive(Default)]
struct Atlas {
    texture: Option<TextureHandle>,
    places: FxHashMap<Key, Rect>,
    next: [usize; 2],
    row: usize,
}

thread_local! {
    static ATLAS: RefCell<Atlas> = RefCell::default();
}

/// Gives the memory back, for a minimised window. Icons are drawn again when they are seen.
pub fn clear_cache() {
    ATLAS.take();
}

impl Atlas {
    fn place(&mut self, ctx: &egui::Context, key: Key) -> Option<(TextureId, Rect)> {
        if let (Some(uv), Some(texture)) = (self.places.get(&key), &self.texture) {
            return Some((texture.id(), *uv));
        }
        let (slug, px, weight) = key;
        let picture = mask(&weighted(icon_svg(slug)?, weight), px)?;
        let side = px as usize;
        if self.next[0] + side + GAP > SIDE {
            self.next = [0, self.next[1] + self.row + GAP];
            self.row = 0;
        }
        if self.texture.is_none() || self.next[1] + side + GAP > SIDE {
            // Full: what is still on screen is drawn again within a frame.
            *self = Self::default();
            let empty = ColorImage::filled([SIDE, SIDE], Color32::TRANSPARENT);
            self.texture = Some(ctx.load_texture("icons", empty, TextureOptions::LINEAR));
        }
        let at = self.next;
        self.next[0] += side + GAP;
        self.row = self.row.max(side);
        let texture = self.texture.as_mut()?;
        texture.set_partial(at, picture, TextureOptions::LINEAR);
        let uv = Rect::from_min_size(
            Pos2::new(at[0] as f32, at[1] as f32) / SIDE as f32,
            Vec2::splat(px as f32 / SIDE as f32),
        );
        self.places.insert(key, uv);
        Some((texture.id(), uv))
    }
}

/// `svg` with every line `percent` as wide.
fn weighted(svg: &str, percent: u16) -> std::borrow::Cow<'_, str> {
    if percent == 100 {
        return svg.into();
    }
    const KEY: &str = "stroke-width=\"";
    let mut out = String::with_capacity(svg.len() + 16);
    for (i, part) in svg.split(KEY).enumerate() {
        if i == 0 {
            out.push_str(part);
            continue;
        }
        out.push_str(KEY);
        let end = part.find('"').unwrap_or(part.len());
        match part[..end].parse::<f32>() {
            Ok(width) => out.push_str(&format!("{:.2}", width * f32::from(percent) / 100.0)),
            Err(_) => out.push_str(&part[..end]),
        }
        out.push_str(&part[end..]);
    }
    out.into()
}

pub(super) fn tree(svg: &str) -> Option<usvg::Tree> {
    usvg::Tree::from_str(svg, &usvg::Options::default()).ok()
}

/// `svg` as a white mask of `px` by `px` pixels.
pub fn mask(svg: &str, px: u32) -> Option<ColorImage> {
    let tree = tree(svg)?;
    let mut picture = tiny_skia::Pixmap::new(px, px)?;
    let scale = |side: f32| px as f32 / side;
    let size = tree.size();
    let fit = tiny_skia::Transform::from_scale(scale(size.width()), scale(size.height()));
    resvg::render(&tree, fit, &mut picture.as_mut());
    let pixels = picture.pixels().iter();
    let pixels = pixels
        .map(|p| Color32::from_white_alpha(p.alpha()))
        .collect();
    Some(ColorImage::new([px as usize; 2], pixels))
}

/// The icon called `slug` in the middle of `rect`.
pub fn paint(painter: &Painter, rect: Rect, slug: &'static str, color: Color32) {
    paint_turned(painter, rect, slug, color, 100, 0.0);
}

/// With lines of another width, turned clockwise by an angle.
pub(super) fn paint_turned(
    painter: &Painter,
    rect: Rect,
    slug: &'static str,
    color: Color32,
    weight: u16,
    angle: f32,
) {
    let ctx = painter.ctx();
    let scale = ctx.pixels_per_point();
    let side = rect.width().min(rect.height());
    if !(side.is_finite() && side > 0.5) || color.a() == 0 {
        return;
    }
    // Sizes in between come from the next larger one, so an icon that grows does not fill the atlas.
    let px = (side * scale).round().max(8.0) as u32;
    let steps = [16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 80, 96, 128, 192];
    let drawn = steps.into_iter().find(|s| px <= *s).unwrap_or(LARGEST);
    let Some((texture, uv)) = ATLAS.with_borrow_mut(|a| a.place(ctx, (slug, drawn, weight))) else {
        debug_assert!(false, "there is no icon called {slug}");
        return;
    };
    let side = px as f32 / scale;
    let corner = rect.center() - Vec2::splat(side * 0.5);
    let corner = (corner.to_vec2() * scale).round() / scale;
    let square = Rect::from_min_size(corner.to_pos2(), Vec2::splat(side));
    if angle == 0.0 {
        painter.image(texture, square, uv, color);
    } else {
        let mut turned = egui::Mesh::with_texture(texture);
        turned.add_rect_with_uv(square, uv, color);
        turned.rotate(egui::emath::Rot2::from_angle(angle), square.center());
        painter.add(turned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::icons::IconKind;

    #[test]
    fn line_widths_follow_the_weight() {
        let svg = r#"<svg stroke-width="1.6"><path stroke-width="1.2"/></svg>"#;
        assert_eq!(weighted(svg, 100), svg);
        assert_eq!(
            weighted(svg, 150),
            r#"<svg stroke-width="2.40"><path stroke-width="1.80"/></svg>"#
        );
    }

    #[test]
    fn every_icon_has_a_drawing() {
        for icon in IconKind::ALL {
            assert!(icon_svg(icon.slug()).is_some(), "{icon:?} has none");
        }
        for slug in ICONS {
            let picture = icon_svg(slug).and_then(|svg| mask(svg, 48));
            let picture = picture.unwrap_or_else(|| panic!("{slug} cannot be read"));
            assert!(
                picture.pixels().iter().any(|p| p.a() > 100),
                "{slug} is empty"
            );
        }
    }
}
