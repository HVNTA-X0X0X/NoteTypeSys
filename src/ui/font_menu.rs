//! The list of all fonts of the computer, each name written in its own font.
//!
//! The names are drawn as small pictures in the background. Loading hundreds of fonts into egui
//! only to show them would take a lot of memory and make it lay out every text again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Color32, ColorImage, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, vec2};
use resvg::tiny_skia;
use skrifa::FontRef;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};

use super::sysfonts::{self, Face};
use super::theme::{accent_ink, fill_soft, text_muted, text_primary};

const ROW: f32 = 28.0;
const WIDE: f32 = 250.0;
/// Height of capital letters in the pictures, in points of the screen.
const SIZE: f32 = 15.0;

#[derive(Default)]
struct State {
    filter: String,
    /// None while it is drawn, or if it cannot be.
    names: HashMap<(String, u32), Option<TextureHandle>>,
    drawn: Option<(Sender<Drawn>, Receiver<Drawn>)>,
}

struct Drawn {
    key: (String, u32),
    picture: Option<ColorImage>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Shows a field to search in and the list. Returns the font that was clicked.
pub fn show(ui: &mut Ui, now: &str) -> Option<String> {
    STATE.with_borrow_mut(|s| list(ui, s, now))
}

fn list(ui: &mut Ui, s: &mut State, now: &str) -> Option<String> {
    let (send, drawn) = s.drawn.get_or_insert_with(channel);
    for d in drawn.try_iter() {
        let picture = d.picture.map(|p| {
            let name = crate::i18n::fill("font {}", &[&d.key.0]);
            ui.ctx().load_texture(name, p, TextureOptions::LINEAR)
        });
        s.names.insert(d.key, picture);
    }
    ui.set_width(WIDE);
    ui.add(
        super::theme::line_edit(&mut s.filter)
            .hint_text(crate::i18n::say("Search fonts"))
            .desired_width(WIDE - 8.0),
    );
    ui.add_space(4.0);
    let fonts = sysfonts::list();
    let mut names: Vec<(&str, Option<&Face>)> = fonts
        .iter()
        .map(|f| (f.family.as_str(), f.plain()))
        .collect();
    if !names.iter().any(|n| n.0 == "Allo") {
        names.push(("Allo", None));
    }
    // A document from another computer may use a font that is not here.
    if !names.iter().any(|n| n.0.eq_ignore_ascii_case(now)) {
        names.push((now, None));
    }
    names.sort_by_key(|n| (!n.0.eq_ignore_ascii_case(now), n.0.to_lowercase()));
    let wanted = s.filter.trim().to_lowercase();
    names.retain(|n| n.0.to_lowercase().contains(&wanted));
    if names.is_empty() {
        ui.label(
            egui::RichText::new(crate::i18n::say("No font has this name")).color(text_muted()),
        );
        return None;
    }
    let sharp = (ui.ctx().pixels_per_point() * 100.0).round() as u32;
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .auto_shrink([false, true])
        .show_rows(ui, ROW, names.len(), |ui, rows| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (name, face) in &names[rows] {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                resp.widget_info(|| {
                    let on = name.eq_ignore_ascii_case(now);
                    egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, *name)
                });
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, fill_soft());
                }
                let on = name.eq_ignore_ascii_case(now);
                let ink = if on { accent_ink() } else { text_primary() };
                let left = rect.left_center() + vec2(10.0, 0.0);
                let key = ((*name).to_owned(), sharp);
                match (s.names.get(&key), face) {
                    (Some(Some(t)), _) => {
                        let size = t.resolution_vec2() * 100.0 / sharp as f32;
                        let at = Rect::from_min_size(left - vec2(0.0, size.y * 0.5), size);
                        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        ui.painter()
                            .with_clip_rect(rect.intersect(ui.clip_rect()))
                            .image(t.id(), at, whole, ink);
                    }
                    (known, face) => {
                        let font = egui::FontId::proportional(14.0);
                        let anchor = egui::Align2::LEFT_CENTER;
                        ui.painter().text(left, anchor, *name, font, ink);
                        if known.is_none()
                            && let Some(face) = face
                        {
                            s.names.insert(key.clone(), None);
                            let (face, send, ctx) =
                                ((*face).clone(), send.clone(), ui.ctx().clone());
                            crate::engine::job_pool::JobPool::global().spawn_background(
                                move || {
                                    let picture = draw(&key.0, &face, SIZE * sharp as f32 / 100.0);
                                    let _ = send.send(Drawn { key, picture });
                                    ctx.request_repaint();
                                },
                            );
                        }
                    }
                }
                if resp.clicked() {
                    chosen = Some((*name).to_owned());
                }
            }
        });
    if chosen.is_some() {
        s.filter.clear();
    }
    chosen
}

struct Outline<'a> {
    path: &'a mut tiny_skia::PathBuilder,
    x: f32,
    base: f32,
    scale: f32,
}

impl Outline<'_> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.base - y * self.scale)
    }
}

impl OutlinePen for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p.0, p.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p.0, p.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, p) = (self.at(x1, y1), self.at(x, y));
        self.path.quad_to(a.0, a.1, p.0, p.1);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, p) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.path.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// `name` in its own font, white on nothing. None for fonts of symbols, which cannot write it.
fn draw(name: &str, face: &Face, size: f32) -> Option<ColorImage> {
    let bytes = std::fs::read(&face.path).ok()?;
    let font = FontRef::from_index(&bytes, face.index).ok()?;
    let as_made = LocationRef::default();
    let units = f32::from(font.metrics(Size::unscaled(), as_made).units_per_em);
    let scale = size / units.max(1.0);
    let (map, shapes) = (font.charmap(), font.outline_glyphs());
    // Symbol fonts call their pictures by the names of letters.
    if map.is_symbol() {
        return None;
    }
    let advance = font.glyph_metrics(Size::unscaled(), as_made);
    let (wide, high) = ((WIDE / SIZE * size) as u32, (size * 1.8).ceil() as u32);
    let mut path = tiny_skia::PathBuilder::new();
    let mut x = 1.0;
    for c in name.chars() {
        let glyph = map.map(c).filter(|g| g.to_u32() != 0)?;
        let mut out = Outline {
            path: &mut path,
            x,
            base: size * 1.25,
            scale,
        };
        let how = DrawSettings::unhinted(Size::unscaled(), as_made);
        shapes.get(glyph)?.draw(how, &mut out).ok()?;
        x += advance.advance_width(glyph)? * scale;
    }
    let mut picture = tiny_skia::Pixmap::new(wide.min(x.ceil() as u32 + 2), high)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(tiny_skia::Color::WHITE);
    let (rule, as_is) = (
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
    );
    picture.fill_path(&path.finish()?, &paint, rule, as_is, None);
    let pixels = picture.pixels().iter();
    let pixels = pixels
        .map(|p| Color32::from_white_alpha(p.alpha()))
        .collect();
    let size = [picture.width() as usize, picture.height() as usize];
    Some(ColorImage::new(size, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_drawn_in_its_font() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ttf");
        std::fs::write(&path, crate::engine::text_outline::SANS).unwrap();
        let face = Face { path, index: 0 };
        let p = draw("Allo", &face, 30.0).unwrap();
        let ink = p.pixels().iter().filter(|c| c.a() > 128).count();
        assert!(ink > 100 && ink < p.pixels().len() / 2, "{ink}");
        assert!(draw("\u{4e00}", &face, 30.0).is_none(), "not in this font");
    }
}
