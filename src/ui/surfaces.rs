//! What bars, menus and sheets are made of, and their shadows.

use egui::{Color32, Frame, InnerResponse, Margin, Painter, Rect, Shadow, Shape, Ui};

use crate::appearance::Material;
pub use crate::engine::glass::Kind;
use crate::engine::glass::{self, Look, Recipe};

// ---- floating surfaces -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    /// Floating toolbar pills and chips.
    Pill,
    /// Popovers and menus attached to a pill.
    Popover,
    /// Sheets and modals.
    Sheet,
}

/// Every shadow in the interface is black at 8%: one soft layer, no hard contact edge.
/// Height is told by blur and offset alone, never by a darker shadow.
pub const SHADOW: Color32 = Color32::from_black_alpha(20);

impl Elevation {
    /// The shadow alone, for things that fade or move by themselves.
    pub fn shadow_under(self, rect: Rect, radius: u8, opacity: f32) -> egui::Shape {
        let mut shadow = self.shadow();
        shadow.color = shadow.color.gamma_multiply(opacity);
        shadow.as_shape(rect, radius).into()
    }

    pub const fn shadow(self) -> Shadow {
        let (dy, blur) = match self {
            Self::Pill => (2, 12),
            Self::Popover => (8, 28),
            Self::Sheet => (16, 48),
        };
        Shadow {
            offset: [0, dy],
            blur,
            spread: 0,
            color: SHADOW,
        }
    }
}

/// Solid fill of a floating surface (pure elevated surface, respects custom card surface colour).
pub fn default_surface_fill(_dark: bool) -> Color32 {
    if let Some(c) = super::theme::effective_surface_bg(crate::appearance::card_bg()) {
        return Color32::from_rgb(c[0], c[1], c[2]);
    }
    super::theme::token_color(super::theme::design_palette().surface_elevated)
}

/// False in low power mode, which has neither glass nor blur.
pub fn is_glassy() -> bool {
    !crate::perf::is_low_power()
}

fn glass_look(ctx: &egui::Context, dark: bool, tint: f32) -> Look {
    Look {
        dark,
        tint,
        pixels_per_point: ctx.pixels_per_point(),
    }
}

/// A round lens, as a thumb or a selection becomes while it is held.
pub fn lens(painter: &Painter, rect: Rect, kind: Kind, opacity: f32) -> Shape {
    let look = glass_look(painter.ctx(), super::theme::is_dark(), 0.5);
    let side = rect.width().min(rect.height());
    let opacity = opacity * painter.opacity();
    glass::shape(rect, side * 0.5, Recipe::new(kind, side, look), opacity)
}

/// A colour the user chose stays plain. In the standard look menus blur what is behind them, under a
/// tint that keeps text as readable as on a plain surface.
pub fn layers(painter: &Painter, rect: Rect, radius: f32, dark: bool, el: Elevation) -> Shape {
    let fill = surface_fill(dark, surface_look(el));
    let side = rect.width().min(rect.height());
    let radius = radius.min(side * 0.5);
    let plain = !is_glassy() || surface_look(el).background.is_some();
    let kind = match crate::appearance::material() {
        _ if plain => None,
        (Material::Glass, tint) => Some((Kind::Regular, tint)),
        (Material::Clear, tint) => Some((Kind::Clear, tint)),
        (Material::Standard, _) => None,
    };
    if let Some((kind, tint)) = kind {
        let mut recipe = Recipe::new(kind, side, glass_look(painter.ctx(), dark, tint));
        if kind == Kind::Regular && rect.width() > 2.0 * rect.height() {
            recipe = recipe.for_a_row();
        }
        // Painters fade colours by themselves, but not callbacks.
        return glass::shape(rect, radius, recipe, painter.opacity());
    }
    let hairline = match (dark, el) {
        (true, Elevation::Sheet) => Color32::from_white_alpha(18),
        (true, Elevation::Popover) => Color32::from_white_alpha(20),
        (true, Elevation::Pill) => Color32::from_white_alpha(16),
        (false, _) => Color32::from_black_alpha(18),
    };
    let line = egui::Stroke::new(1.0_f32, hairline);
    let mut shapes = vec![Shape::Rect(el.shadow().as_shape(rect, radius as u8))];
    let mut fill = fill;
    if el == Elevation::Popover && !plain {
        shapes.push(glass::shape(
            rect,
            radius,
            Recipe::frost(20.0),
            painter.opacity(),
        ));
        fill = fill.gamma_multiply(if dark { 0.70 } else { 0.76 });
    }
    shapes.push(Shape::rect_filled(rect, radius, fill));
    shapes.push(Shape::rect_stroke(
        rect,
        radius,
        line,
        egui::StrokeKind::Inside,
    ));
    Shape::Vec(shapes)
}

#[inline]
fn surface_look(el: Elevation) -> crate::appearance::SurfaceLook {
    let mut s = match el {
        Elevation::Pill => return crate::appearance::SurfaceLook::default(),
        Elevation::Popover => crate::appearance::surface_look(true),
        Elevation::Sheet => crate::appearance::surface_look(false),
    };
    s.background = super::theme::effective_surface_bg(s.background);
    s
}

fn surface_fill(dark: bool, look: crate::appearance::SurfaceLook) -> Color32 {
    super::theme::effective_surface_bg(look.background).map_or_else(
        || default_surface_fill(dark),
        |c| Color32::from_rgb(c[0], c[1], c[2]),
    )
}

/// Blurs and dims the whole window behind a sheet, or only dims it when the sheet is glass.
pub fn paint_modal_backdrop_blur(ctx: &egui::Context, id: egui::Id, dark: bool) {
    let screen = ctx.content_rect();
    if !screen.is_positive() {
        return;
    }
    let t = super::motion::enter_progress(ctx, id.with("bd_blur_enter")).clamp(0.0, 1.0);
    let layer = egui::LayerId::new(egui::Order::Middle, id.with("modal_blur_bg"));
    let painter = ctx.layer_painter(layer);
    if is_glassy() && crate::appearance::material().0 != Material::Standard {
        // Glass needs something to bend. It stands out by its edge, over a page that is only dimmed.
        painter.rect_filled(
            screen,
            0.0,
            Color32::from_black_alpha((if dark { 72.0 } else { 26.0 } * t) as u8),
        );
        return;
    }
    let blurs = is_glassy();
    if blurs {
        // The window comes out of focus instead of a blurred picture fading in over it.
        painter.add(glass::shape(screen, 0.0, Recipe::frost(22.0 * t), 1.0));
    }
    let veil = match (dark, blurs) {
        (true, true) => Color32::from_black_alpha((46.0 * t) as u8),
        (true, false) => Color32::from_black_alpha((72.0 * t) as u8),
        (false, true) => Color32::from_rgba_unmultiplied(248, 248, 250, (112.0 * t) as u8),
        (false, false) => Color32::from_rgba_unmultiplied(248, 248, 250, (150.0 * t) as u8),
    };
    painter.rect_filled(screen, 0.0, veil);
}

/// Gives egui's own menus the material of every other menu. Call once at the end of a frame.
pub fn dress_menus(ctx: &egui::Context) {
    if !is_glassy() || surface_look(Elevation::Popover).background.is_some() {
        return;
    }
    let dark = super::theme::is_dark();
    let plain = ctx.global_style().visuals.window_fill;
    let menus: Vec<egui::LayerId> = ctx.memory(|m| {
        let shown = m.areas().visible_layer_ids().into_iter();
        shown
            .filter(|l| l.order == egui::Order::Foreground)
            .collect()
    });
    for layer in menus {
        // A frame is one shape, its shadow and then its fill, and a fading one is less opaque.
        let first = egui::layers::ShapeIdx(0);
        let found = ctx.graphics(|g| {
            let list = g.get(layer)?;
            let frame = list.all_entries().next()?;
            let Shape::Vec(parts) = &frame.shape else {
                return None;
            };
            let [Shape::Rect(_), Shape::Rect(face)] = parts.as_slice() else {
                return None;
            };
            let opacity = f32::from(face.fill.a()) / f32::from(plain.a().max(1));
            let same = plain.gamma_multiply(opacity).to_array();
            let near = |(a, b): (u8, u8)| a.abs_diff(b) <= 2;
            let ours = face.fill.to_array().into_iter().zip(same).all(near);
            (ours && opacity > 0.0).then_some((
                face.rect,
                face.corner_radius.nw,
                opacity,
                frame.clip_rect,
            ))
        });
        if let Some((rect, radius, opacity, clip)) = found {
            let mut painter = Painter::new(ctx.clone(), layer, clip);
            painter.set_opacity(opacity);
            let all = layers(&painter, rect, f32::from(radius), dark, Elevation::Popover);
            painter.set(first, all);
        }
    }
}

pub fn paint(painter: &Painter, rect: Rect, radius: f32, dark: bool, el: Elevation) {
    painter.add(layers(painter, rect, radius, dark, el));
}

/// A floating surface behind its contents.
pub fn frame<R>(
    ui: &mut Ui,
    radius: u8,
    el: Elevation,
    margin: Margin,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    use crate::appearance::Corners;

    let dark = super::theme::is_dark();
    let look = surface_look(el);
    let radius = match look.corners {
        Some(Corners::Sharp) => 4,
        Some(Corners::Soft) | None => radius,
        Some(Corners::Pill) => radius.max(28),
    };
    let slot = ui.painter().add(Shape::Noop);
    let out = Frame::new()
        .inner_margin(margin)
        .corner_radius(radius)
        .show(ui, |ui| {
            if el == Elevation::Pill {
                super::theme::on_bar(ui, |ui| {
                    if is_glassy() {
                        super::theme::on_glass(ui, |ui| super::theme::on_bar(ui, add))
                    } else {
                        add(ui)
                    }
                })
            } else {
                super::theme::with_surface(ui, look, add)
            }
        });
    let rect = out.response.rect;
    // Bars are capsules.
    let bar = el == Elevation::Pill && look.corners.is_none() && rect.size().min_elem() <= 64.0;
    let radius = if bar {
        rect.size().min_elem() * 0.5
    } else {
        f32::from(radius)
    };
    let all = layers(ui.painter(), rect, radius, dark, el);
    ui.painter().set(slot, all);
    out
}

/// A frame that turns to glass with the rest. Without glass it looks as it says.
pub trait OrGlass {
    fn show_or_glass<R>(
        self,
        ui: &mut Ui,
        el: Elevation,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R>;
}

impl OrGlass for Frame {
    fn show_or_glass<R>(
        self,
        ui: &mut Ui,
        el: Elevation,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        if !is_glassy() {
            return self.shadow(el.shadow()).show(ui, add);
        }
        let radius = self.corner_radius.nw.max(14);
        let out = frame(ui, radius, el, self.inner_margin, add);
        // A thick line says something. A hairline only marks the edge, and glass has its own.
        if self.stroke.width > 1.5 {
            ui.painter().rect_stroke(
                out.response.rect,
                radius,
                self.stroke,
                egui::StrokeKind::Inside,
            );
        }
        out
    }
}

/// Unified response returned by NoteTypeSys's canonical NSM modal hosts, insulating callers from
/// `egui` internal modal re-export paths while exposing `.inner`, `.response`, and `.should_close()`.
pub struct NsmModalResponse<R> {
    pub inner: R,
    pub response: egui::Response,
    should_close: bool,
}

impl<R> NsmModalResponse<R> {
    #[inline]
    pub fn should_close(&self) -> bool {
        self.should_close
    }
}

/// Canonical low-level NSM modal host: paints real Gaussian backdrop blur and configures the
/// frameless `egui::Modal` with consistent backdrop dimming so callers using custom `surfaces::frame`
/// geometry share a single modal host across the entire codebase.
pub fn nsm_modal_raw<R>(
    ctx: &egui::Context,
    id: egui::Id,
    dark_backdrop_alpha: u8,
    light_backdrop_alpha: u8,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> NsmModalResponse<R> {
    let dark = super::theme::is_dark();
    paint_modal_backdrop_blur(ctx, id, dark);
    let modal = egui::Modal::new(id)
        .frame(Frame::NONE)
        .backdrop_color(Color32::from_black_alpha(if dark {
            dark_backdrop_alpha
        } else {
            light_backdrop_alpha
        }))
        .show(ctx, add_contents);
    super::nsm::motion::modal_pop_in(
        ctx,
        modal.response.layer_id,
        id,
        modal.response.rect.center(),
    );
    let should_close = modal.should_close();
    NsmModalResponse {
        inner: modal.inner,
        response: modal.response,
        should_close,
    }
}

/// Host of a search palette: its top edge stays where it is while the list below grows and shrinks.
pub fn nsm_palette<R>(
    ctx: &egui::Context,
    id: egui::Id,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> NsmModalResponse<R> {
    let dark = super::theme::is_dark();
    paint_modal_backdrop_blur(ctx, id, dark);
    let top = (ctx.content_rect().height() * 0.14).round();
    let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, [0.0, top]);
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(Frame::NONE)
        .backdrop_color(Color32::from_black_alpha(if dark { 100 } else { 36 }))
        .show(ctx, add_contents);
    super::nsm::motion::modal_pop_in(
        ctx,
        modal.response.layer_id,
        id,
        modal.response.rect.center_top(),
    );
    let should_close = modal.should_close();
    NsmModalResponse {
        inner: modal.inner,
        response: modal.response,
        should_close,
    }
}

/// Canonical NSM centered dialog host: paints real Gaussian backdrop blur and wraps content in
/// an opaque `Elevation::Sheet` card with 16 px corners and 16 px padding.
pub fn nsm_modal_dialog<R>(
    ctx: &egui::Context,
    id: egui::Id,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> NsmModalResponse<R> {
    nsm_modal_raw(ctx, id, 84, 34, |ui| {
        frame(ui, 16, Elevation::Sheet, Margin::same(16), add_contents).inner
    })
}

/// Canonical NSM UI centered modal host with fixed width and automatic Escape/outside-click handling.
pub fn nsm_modal_shell<R>(
    ctx: &egui::Context,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let id = egui::Id::unique(id_salt);
    let modal = nsm_modal_dialog(ctx, id, |ui| {
        ui.set_width(width);
        add_contents(ui)
    });
    let closed = modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
    (modal.inner, closed)
}
