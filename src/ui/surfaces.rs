//! Opaque UI surfaces and elevation shadows.

use egui::{Color32, Frame, InnerResponse, Margin, Painter, Rect, Shadow, Shape, Ui};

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

impl Elevation {
    /// Crisp floating elevation: tight contact shadow + soft ambient shadow.
    fn shadows(self, dark: bool) -> [Shadow; 2] {
        let k = if dark { 1.9 } else { 1.0 };
        let a = |v: f32| (v * k).min(255.0) as u8;
        let (contact, ambient, dy, blur) = match self {
            Self::Pill => (20.0, 24.0, 5, 16),
            Self::Popover => (24.0, 34.0, 8, 24),
            Self::Sheet => (28.0, 46.0, 14, 42),
        };
        [
            Shadow {
                offset: [0, 1],
                blur: 3,
                spread: 0,
                color: Color32::from_black_alpha(a(contact)),
            },
            Shadow {
                offset: [0, dy],
                blur,
                spread: 0,
                color: Color32::from_black_alpha(a(ambient)),
            },
        ]
    }
}

/// Solid fill of a floating surface (pure elevated surface, respects custom card surface colour).
pub fn default_surface_fill(_dark: bool) -> Color32 {
    if let Some(c) = super::theme::effective_surface_bg(crate::appearance::card_bg()) {
        return Color32::from_rgb(c[0], c[1], c[2]);
    }
    super::theme::token_color(super::theme::design_palette().surface_elevated)
}

fn layers(rect: Rect, radius: f32, dark: bool, el: Elevation, fill: Color32) -> [Shape; 4] {
    let radius = radius.min(rect.width().min(rect.height()) * 0.5);
    let [contact, ambient] = el.shadows(dark);
    let hairline = super::theme::border_subtle();
    [
        Shape::Rect(contact.as_shape(rect, radius as u8)),
        Shape::Rect(ambient.as_shape(rect, radius as u8)),
        Shape::rect_filled(rect, radius, fill),
        Shape::rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0_f32, hairline),
            egui::StrokeKind::Inside,
        ),
    ]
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

/// Paint a real Gaussian-blurred + softly dimmed viewport backdrop behind centered modals
/// (Settings, New Notebook, Export/Import sheets, Delete confirmations, Quick Look, etc.).
pub fn paint_modal_backdrop_blur(ctx: &egui::Context, id: egui::Id, dark: bool) {
    let screen = ctx.screen_rect();
    if !screen.is_positive() {
        return;
    }
    let t = super::motion::enter_progress(ctx, id.with("bd_blur_enter")).clamp(0.0, 1.0);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        id.with("modal_blur_bg"),
    ));

    // 1. Real 3-pass Gaussian-blurred live viewport backdrop (hardware bilinear upscaled)
    let drew_blur = super::backdrop_blur::paint(ctx, &painter, screen, t, dark);

    // 2. Subtle dark/light focus tint over the real blur (zero gray rectangle)
    let tint_a = if drew_blur {
        if dark { 46.0 } else { 30.0 }
    } else if dark {
        64.0
    } else {
        36.0
    };
    let frost_tint = if dark {
        Color32::from_black_alpha((tint_a * t).round().clamp(0.0, 255.0) as u8)
    } else {
        Color32::from_white_alpha((tint_a * t).round().clamp(0.0, 255.0) as u8)
    };
    painter.rect_filled(screen, egui::CornerRadius::ZERO, frost_tint);

    let vig_a = ((if dark { 50.0 } else { 24.0 }) * t)
        .round()
        .clamp(0.0, 255.0) as u8;
    let vig = Color32::from_black_alpha(vig_a);
    let edge_h = (screen.height() * 0.14).clamp(24.0, 96.0);
    painter.rect_filled(
        Rect::from_min_max(
            screen.left_top(),
            egui::pos2(screen.right(), screen.top() + edge_h),
        ),
        egui::CornerRadius::ZERO,
        vig.gamma_multiply(0.55),
    );
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(screen.left(), screen.bottom() - edge_h),
            screen.right_bottom(),
        ),
        egui::CornerRadius::ZERO,
        vig.gamma_multiply(0.65),
    );
}

pub fn paint(painter: &Painter, rect: Rect, radius: f32, dark: bool, el: Elevation) {
    let fill = surface_fill(dark, surface_look(el));
    painter.extend(layers(rect, radius, dark, el, fill));
}

/// A floating surface with a crisp opaque NSM fill and shadow behind its contents.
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
                add(ui)
            } else {
                super::theme::with_surface(ui, look, add)
            }
        });
    let fill = surface_fill(dark, look);
    ui.painter().set(
        slot,
        Shape::Vec(layers(out.response.rect, radius as f32, dark, el, fill).into()),
    );
    out
}

/// Unified response returned by NoteTypeSys's canonical NSM modal hosts, insulating callers from
/// `egui` internal modal re-export paths while exposing `.inner`, `.response`, and `.should_close()`.
pub struct NsmModalResponse<R> {
    #[allow(dead_code)]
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
#[allow(dead_code)]
pub fn nsm_modal_shell<R>(
    ctx: &egui::Context,
    id_salt: impl std::hash::Hash,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let id = egui::Id::new(id_salt);
    let modal = nsm_modal_dialog(ctx, id, |ui| {
        ui.set_width(width);
        add_contents(ui)
    });
    let closed = modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
    (modal.inner, closed)
}
