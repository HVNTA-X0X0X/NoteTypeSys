//! Magic UI (`magicui.design`) + Kokonut UI 3D Flick Card native Rust/`egui` components.
//!
//! - `paint_progressive_blur`: Multi-band cubic-eased edge blur/fade for scroll viewports
//! - `animated_theme_toggler`: NoteTypeSys `sun` <-> `moon` morph toggle with circular view-transition ripple
//! - `blur_fade`: Staggered ease-out reveal with opacity, upward drift & soft frosted halo (0% idle CPU)
//! - `shimmer_button`: Capsule primary CTA with hover/press diagonal specular shimmer sweep (0% idle CPU)
//! - `flick_card`: 3D perspective Y-axis flip card with edge thickness bevel, diagonal glass sheen & FSRS/ticket layout

use crate::ui::spoken::Tip as _;
use std::f32::consts::PI;

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2,
    vec2,
};
use notesys_design_system::kokonut::Spring1D;

use super::theme::{accent_color, design_palette, semibold_family, text_primary, token_color};
use crate::appearance::ThemeReveal;
use crate::perf::{RepaintTier, request_repaint_tier};

use super::nsm::{frame_dt, motion_pref};

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

// ================================================================================================
// 1. Progressive Blur (`magicui.design/docs/components/progressive-blur`)
// ================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurEdge {
    Top,
}

/// Paint a 6-band cubic-eased progressive blur/fade scrim along one edge of a scroll container.
pub fn paint_progressive_blur(
    painter: &egui::Painter,
    viewport: Rect,
    edge: BlurEdge,
    surface_bg: Color32,
    depth: f32,
) {
    if depth <= 1.0 || !viewport.is_positive() {
        return;
    }
    const BANDS: usize = 6;
    for i in 0..BANDS {
        let t0 = i as f32 / BANDS as f32;
        let t1 = (i + 1) as f32 / BANDS as f32;
        // Strongest opacity at the outer edge (t=0), fading smoothly to 0 at t=1.
        let mid = (t0 + t1) * 0.5;
        let strength = (1.0 - mid).powi(2) * 0.92;
        let col = surface_bg.gamma_multiply(strength);
        let d0 = t0 * depth;
        let d1 = t1 * depth;
        let band_rect = match edge {
            BlurEdge::Top => Rect::from_min_max(
                pos2(viewport.left(), viewport.top() + d0),
                pos2(
                    viewport.right(),
                    (viewport.top() + d1).min(viewport.bottom()),
                ),
            ),
        };
        if band_rect.is_positive() {
            painter.rect_filled(band_rect, CornerRadius::ZERO, col);
        }
    }
}

// ================================================================================================
// 2. Animated Theme Toggler (`magicui.design/docs/components/animated-theme-toggler`)
// ================================================================================================

use std::cell::RefCell;

#[derive(Clone, Copy)]
struct ThemeTogglerState {
    press_scale: Spring1D,
}

impl Default for ThemeTogglerState {
    fn default() -> Self {
        Self {
            press_scale: Spring1D::new(1.0, 520.0, 34.0),
        }
    }
}

/// Draw a crisp Lucide-style outline Sun icon (hollow center ring + 8 rotated rays).
fn paint_sun_vector(p: &egui::Painter, c: Pos2, radius: f32, angle_rad: f32, color: Color32) {
    let core_r = radius * 0.44;
    let r0 = radius * 0.72;
    let r1 = radius * 1.02;
    p.circle_stroke(c, core_r, Stroke::new(1.5_f32, color));
    for i in 0..8 {
        let a = angle_rad + (i as f32) * std::f32::consts::FRAC_PI_4;
        let (s, cs) = a.sin_cos();
        p.line_segment(
            [
                pos2(c.x + cs * r0, c.y + s * r0),
                pos2(c.x + cs * r1, c.y + s * r1),
            ],
            Stroke::new(1.5_f32, color),
        );
    }
}

/// Draw a crisp Lucide-style outline Crescent Moon icon via exact circle-circle horn intersection
/// in local coordinates (rigid under rotation, zero background-fill mask).
fn paint_moon_vector(p: &egui::Painter, c: Pos2, radius: f32, angle_rad: f32, color: Color32) {
    let (sa, ca) = angle_rad.sin_cos();
    let rot = |x: f32, y: f32| -> Pos2 {
        pos2(
            c.x + (x * ca - y * sa) * radius,
            c.y + (x * sa + y * ca) * radius,
        )
    };
    let big_r = 0.88_f32;
    let cut_r = 0.72_f32;
    let icx = 0.36_f32;
    let icy = -0.36_f32;
    let d = icx.hypot(icy);
    let along = (big_r * big_r - cut_r * cut_r + d * d) / (2.0 * d);
    let perp = (big_r * big_r - along * along).max(0.0).sqrt();
    let (ux, uy) = (icx / d, icy / d);
    let (px, py) = (-uy, ux);
    let tip1 = (along * ux + perp * px, along * uy + perp * py);
    let tip2 = (along * ux - perp * px, along * uy - perp * py);

    let o0 = tip1.1.atan2(tip1.0);
    let mut o1 = tip2.1.atan2(tip2.0);
    if o1 <= o0 {
        o1 += std::f32::consts::TAU;
    }
    // Walk the long outer arc (the side away from the cutout) from tip1 -> tip2
    let mut pts = Vec::with_capacity(28);
    if (o1 - o0) < PI {
        // Flip sweep to take the major arc (> 180 deg)
        let sweep = std::f32::consts::TAU - (o1 - o0);
        for i in 0..=16 {
            let a = o0 - (i as f32 / 16.0) * sweep;
            pts.push(rot(a.cos() * big_r, a.sin() * big_r));
        }
    } else {
        let sweep = o1 - o0;
        for i in 0..=16 {
            let a = o0 + (i as f32 / 16.0) * sweep;
            pts.push(rot(a.cos() * big_r, a.sin() * big_r));
        }
    }
    // Walk the inner cutout arc back from tip2 -> tip1 along the side facing the origin
    let i0 = (tip2.1 - icy).atan2(tip2.0 - icx);
    let i1 = (tip1.1 - icy).atan2(tip1.0 - icx);
    let mut diff = i1 - i0;
    while diff > PI {
        diff -= std::f32::consts::TAU;
    }
    while diff < -PI {
        diff += std::f32::consts::TAU;
    }
    for i in 1..10 {
        let a = i0 + (i as f32 / 10.0) * diff;
        pts.push(rot(icx + a.cos() * cut_r, icy + a.sin() * cut_r));
    }
    p.add(egui::epaint::PathShape::closed_line(
        pts,
        Stroke::new(1.5_f32, color),
    ));
}

/// Magic UI Animated Theme Toggler (`magicui.design/docs/components/animated-theme-toggler`):
/// - Crisp circular icon button (`show_label == false`, showing Sun in Dark / Moon in Light)
///   or labelled pill (`show_label == true`, showing matching icon + "Dark" / "Light")
/// - Spring press feedback, smooth rotating Sun <-> Moon cross-fade, and TRUE full-window
///   View-Transition clip-path reveal across all 7 shapes (0% idle CPU, 0 bytes idle VRAM).
///
/// Clicking automatically queues [`request_animated_theme_toggle`] so callers do NOT need to
/// mutate `app.tools.theme_mode` manually (and shouldn't, so the old-theme framebuffer is captured
/// cleanly before the flip). Returns `true` on the click frame.
pub fn animated_theme_toggler(ui: &mut Ui, id: Id, is_dark_now: bool, show_label: bool) -> bool {
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);

    let size = if show_label {
        vec2(84.0, 28.0)
    } else {
        vec2(28.0, 28.0)
    };
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            is_dark_now,
            crate::i18n::say("Toggle theme"),
        )
    });

    let mut st = ui
        .ctx()
        .data_mut(|d| d.get_temp::<ThemeTogglerState>(id).unwrap_or_default());
    st.press_scale.target = if resp.is_pointer_button_down_on() {
        0.91
    } else if resp.hovered() {
        1.04
    } else {
        1.0
    };
    let mut animating = st.press_scale.step(dt, pref);

    let toggled = resp.clicked();
    if toggled {
        let target_mode = if is_dark_now { 1 } else { 2 };
        request_animated_theme_toggle(ui.ctx(), rect.center(), target_mode);
        animating = true;
    }

    let pal = design_palette();
    // On a bar it is one button among others, and only shows itself under the pointer.
    let plain = crate::ui::theme::control_radius(0) > 0;
    let bg = if plain && !resp.hovered() {
        Color32::TRANSPARENT
    } else if resp.is_pointer_button_down_on() {
        token_color(pal.surface_secondary)
    } else if resp.hovered() {
        token_color(pal.surface_secondary).gamma_multiply(0.95)
    } else {
        token_color(pal.surface_elevated)
    };
    let border_col = if plain {
        Color32::TRANSPARENT
    } else if resp.hovered() {
        accent_color().gamma_multiply(0.75)
    } else {
        token_color(pal.border_subtle)
    };
    let draw_rect = Rect::from_center_size(
        rect.center(),
        rect.size() * st.press_scale.x.clamp(0.88, 1.06),
    );
    let radius = CornerRadius::same(16);
    ui.painter().rect(
        draw_rect,
        radius,
        bg,
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );

    let icon_center = if show_label {
        pos2(draw_rect.left() + 15.0, draw_rect.center().y)
    } else {
        draw_rect.center()
    };

    // In icon-only mode (Magic UI exact spec): show Sun in Dark mode (click -> Light) and Moon in Light mode (click -> Dark).
    // In labelled pill mode: show Moon with "Dark" and Sun with "Light" so icon and text always match.
    let show_moon = if show_label {
        is_dark_now
    } else {
        !is_dark_now
    };
    let morph_t = super::motion::tween(
        ui.ctx(),
        id.with("magic_theme_rot_t"),
        show_moon as u8 as f32,
        0.34,
        super::motion::EASE_OUT,
    );
    let p = ui.painter();
    let fg = text_primary();

    let sun_alpha = (1.0 - morph_t).clamp(0.0, 1.0);
    if sun_alpha > 0.03 {
        let sun_scale = 0.65 + 0.35 * sun_alpha;
        let sun_rot = morph_t * std::f32::consts::FRAC_PI_2;
        paint_sun_vector(
            p,
            icon_center,
            7.2 * sun_scale,
            sun_rot,
            fg.gamma_multiply(sun_alpha),
        );
    }
    let moon_alpha = morph_t.clamp(0.0, 1.0);
    if moon_alpha > 0.03 {
        let moon_scale = 0.65 + 0.35 * moon_alpha;
        let moon_rot = -(1.0 - morph_t) * std::f32::consts::FRAC_PI_2;
        paint_moon_vector(
            p,
            icon_center,
            7.2 * moon_scale,
            moon_rot,
            fg.gamma_multiply(moon_alpha),
        );
    }

    if show_label {
        ui.painter().text(
            pos2(draw_rect.left() + 29.0, draw_rect.center().y),
            Align2::LEFT_CENTER,
            if is_dark_now {
                crate::i18n::say("Dark")
            } else {
                crate::i18n::say("Light")
            },
            FontId::new(12.0, semibold_family()),
            fg,
        );
    }

    ui.ctx().data_mut(|d| d.insert_temp(id, st));
    if animating {
        request_repaint_tier(RepaintTier::Continuous);
    }
    let _ = resp.tip(if is_dark_now {
        crate::i18n::say("Switch to light mode")
    } else {
        crate::i18n::say("Switch to dark mode")
    });
    toggled
}

/// How long the new theme takes to cover the window.
const REVEAL_SECONDS: f32 = 0.45;

struct PendingThemeToggle {
    origin: Pos2,
    target_mode: u8,
    wait_frames: u8,
}

struct ActiveThemeReveal {
    snapshot: Option<egui::TextureHandle>,
    t: f32,
    origin: Pos2,
    max_r: f32,
    aspect: f32,
    to_dark: bool,
    variant: ThemeReveal,
}

#[derive(Default)]
struct ThemeTransitionHost {
    pending: Option<PendingThemeToggle>,
    active: Option<ActiveThemeReveal>,
}

thread_local! {
    static THEME_HOST: RefCell<ThemeTransitionHost> = RefCell::new(ThemeTransitionHost::default());
}

/// Returns `true` while a theme capture or animated View-Transition reveal is active.
pub fn is_theme_transition_active() -> bool {
    THEME_HOST.with(|h| {
        let host = h.borrow();
        host.pending.is_some() || host.active.is_some()
    })
}

/// Request a true Magic UI View-Transition clip-path theme toggle:
/// 1. Captures the live OLD-theme framebuffer via `ViewportCommand::Screenshot`.
/// 2. On the next frame, [`poll_theme_reveal_capture`] uploads the snapshot, switches `theme_mode`,
///    clears dark surface overrides when entering Light mode, and expands the real NEW theme
///    outward through the chosen clip-path shape.
pub fn request_animated_theme_toggle(ctx: &egui::Context, origin: Pos2, target_mode: u8) {
    // Ignore rapid re-clicks while a theme transition is already pending or animating
    // so multiple reveal circles can never overlap on screen.
    if is_theme_transition_active() {
        return;
    }
    let reduced = super::motion::reduced(ctx);
    THEME_HOST.with(|h| {
        let mut host = h.borrow_mut();
        host.pending = Some(PendingThemeToggle {
            origin,
            target_mode: target_mode.min(2),
            wait_frames: if reduced { 10 } else { 0 },
        });
    });
    if !reduced {
        let wake = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |img| {
                if let Ok(mut g) = PENDING_THEME_SHOT.lock() {
                    *g = Some(img);
                }
                wake.request_repaint();
            }),
        ));
    }
    ctx.request_repaint();
}

/// Call near the top of `NoteSysApp::update` BEFORE `sync_theme`.
/// Consumes the captured old-theme framebuffer, flips `theme_mode` cleanly, and launches the
/// pixel-exact inverted-hole clip-path reveal.
static PENDING_THEME_SHOT: std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>> =
    std::sync::Mutex::new(None);

pub fn poll_theme_reveal_capture(ctx: &egui::Context, theme_mode: &mut u8, os_dark: bool) {
    let pending_check = THEME_HOST.with(|h| h.borrow().pending.is_some());
    if !pending_check {
        return;
    }

    let shot = PENDING_THEME_SHOT.lock().ok().and_then(|mut g| g.take());

    let commit: Option<(PendingThemeToggle, Option<egui::TextureHandle>)> = THEME_HOST.with(|h| {
        let mut host = h.borrow_mut();
        let mut pend = host.pending.take()?;
        if let Some(img) = shot {
            let tex = ctx.load_texture(
                "notesys_theme_old_snapshot",
                img.as_ref().clone(),
                egui::TextureOptions::LINEAR,
            );
            Some((pend, Some(tex)))
        } else if pend.wait_frames >= 3 {
            // Reduced motion or headless compositor without screenshots: still flip cleanly!
            Some((pend, None))
        } else {
            pend.wait_frames = pend.wait_frames.saturating_add(1);
            host.pending = Some(pend);
            None
        }
    });

    let Some((pend, snapshot)) = commit else {
        ctx.request_repaint();
        return;
    };

    let want_dark = match pend.target_mode {
        1 => false,
        2 => true,
        _ => os_dark,
    };
    *theme_mode = pend.target_mode;
    // Clear dark-only custom surface overrides when switching to Light mode so every panel turns light!
    if !want_dark {
        let mut a = crate::appearance::get();
        if a.menus.background.is_some()
            || a.settings.background.is_some()
            || a.card_bg.is_some()
            || a.sidebar_bg.is_some()
            || a.home_bg.is_some()
        {
            a.menus.background = None;
            a.settings.background = None;
            a.card_bg = None;
            a.sidebar_bg = None;
            a.home_bg = None;
            crate::appearance::set(a);
        }
    }
    super::motion::begin_theme_switch(ctx);

    if !super::motion::reduced(ctx) && snapshot.is_some() {
        let screen = ctx.content_rect();
        let eff_origin = pend.origin;
        let max_r = (eff_origin.x - screen.left())
            .max(screen.right() - eff_origin.x)
            .hypot((eff_origin.y - screen.top()).max(screen.bottom() - eff_origin.y))
            .max(64.0);
        let aspect = (screen.width() / screen.height().max(1.0)).clamp(0.5, 3.0);
        THEME_HOST.with(|h| {
            h.borrow_mut().active = Some(ActiveThemeReveal {
                snapshot,
                t: 0.0,
                origin: eff_origin,
                max_r,
                aspect,
                to_dark: want_dark,
                variant: crate::appearance::get().theme_reveal,
            });
        });
        request_repaint_tier(RepaintTier::Continuous);
    }
}

/// Build the inner reveal polygon around `c` for a [`ThemeReveal`] shape.
fn reveal_polygon_pts(variant: ThemeReveal, c: Pos2, r: f32, aspect: f32) -> Vec<Pos2> {
    match variant {
        ThemeReveal::Circle => {
            const N: usize = 64;
            (0..N)
                .map(|i| {
                    let a = (i as f32 / N as f32) * std::f32::consts::TAU;
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect()
        }
        ThemeReveal::Square => {
            let s = r * 1.15;
            vec![
                pos2(c.x - s, c.y - s),
                pos2(c.x + s, c.y - s),
                pos2(c.x + s, c.y + s),
                pos2(c.x - s, c.y + s),
            ]
        }
        ThemeReveal::Rectangle => {
            let hw = r * aspect.sqrt();
            let hh = r / aspect.sqrt();
            vec![
                pos2(c.x - hw, c.y - hh),
                pos2(c.x + hw, c.y - hh),
                pos2(c.x + hw, c.y + hh),
                pos2(c.x - hw, c.y + hh),
            ]
        }
        ThemeReveal::Diamond => {
            let s = r * 1.45;
            vec![
                pos2(c.x, c.y - s),
                pos2(c.x + s, c.y),
                pos2(c.x, c.y + s),
                pos2(c.x - s, c.y),
            ]
        }
        ThemeReveal::Triangle => {
            let s = r * 2.05;
            (0..3)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * (std::f32::consts::TAU / 3.0);
                    pos2(c.x + a.cos() * s, c.y + a.sin() * s)
                })
                .collect()
        }
        ThemeReveal::Hexagon => {
            let s = r * 1.25;
            (0..6)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_6 + i as f32 * (std::f32::consts::TAU / 6.0);
                    pos2(c.x + a.cos() * s, c.y + a.sin() * s)
                })
                .collect()
        }
        ThemeReveal::Star => {
            let outer = r * 2.35;
            let inner = outer * 0.44;
            (0..10)
                .map(|i| {
                    let a =
                        -std::f32::consts::FRAC_PI_2 + i as f32 * (std::f32::consts::TAU / 10.0);
                    let rad = if i % 2 == 0 { outer } else { inner };
                    pos2(c.x + a.cos() * rad, c.y + a.sin() * rad)
                })
                .collect()
        }
    }
}

/// Paint the true View-Transition inverted-hole clip-path reveal overlay at the top of the frame.
/// Renders the REAL old-theme framebuffer outside the expanding shape while the REAL new theme
/// shines through inside; drops GPU texture immediately on settle (0% idle CPU, 0 B idle VRAM).
pub fn paint_theme_reveal_overlay(ctx: &egui::Context) {
    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
    let screen = ctx.content_rect();
    if screen.width() < 2.0 || screen.height() < 2.0 {
        return;
    }

    let mut done = false;
    THEME_HOST.with(|h| {
        let mut host = h.borrow_mut();
        let Some(ref mut st) = host.active else {
            return;
        };
        st.t = (st.t + dt / REVEAL_SECONDS).min(1.0);
        let e = ease_in_out_cubic(st.t);
        let r = (st.max_r * e).max(1.0);
        let fade = (1.0 - st.t).powf(1.25);

        let overlay = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::unique("notesys_theme_reveal_layer"),
        ));

        let inner_pts = reveal_polygon_pts(st.variant, st.origin, r, st.aspect);
        let n = inner_pts.len();

        if let Some(ref tex) = st.snapshot
            && n >= 3
        {
            // Single-draw-call inverted-hole mesh textured with the exact OLD theme snapshot!
            let outer_r = st.max_r * 3.2;
            let sw = screen.width();
            let sh = screen.height();
            let uv_of =
                |p: Pos2| -> Pos2 { pos2((p.x - screen.left()) / sw, (p.y - screen.top()) / sh) };

            let mut mesh = Mesh::with_texture(tex.id());
            mesh.vertices.reserve(n * 2);
            mesh.indices.reserve(n * 6);

            for &pi in &inner_pts {
                let d = pi - st.origin;
                let len = d.length().max(1e-4);
                let qi = st.origin + d * (outer_r / len);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: pi,
                    uv: uv_of(pi),
                    color: Color32::WHITE,
                });
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: qi,
                    uv: uv_of(qi),
                    color: Color32::WHITE,
                });
            }
            for i in 0..n {
                let next = (i + 1) % n;
                let a = (i * 2) as u32;
                let b = a + 1;
                let c_i = (next * 2) as u32;
                let d_i = c_i + 1;
                mesh.indices.extend_from_slice(&[a, b, c_i, b, d_i, c_i]);
            }
            overlay.add(Shape::mesh(mesh));
        }

        // Crisp subtle leading specular edge along the expanding clip-path boundary
        if n >= 3 && fade > 0.02 {
            let ring_col = if st.to_dark {
                accent_color().gamma_multiply(0.50 * fade)
            } else {
                Color32::from_white_alpha((180.0 * fade).round().clamp(0.0, 255.0) as u8)
            };
            overlay.add(egui::epaint::PathShape::closed_line(
                inner_pts,
                Stroke::new(1.5_f32, ring_col),
            ));
        }

        if st.t >= 1.0 {
            done = true;
        }
    });

    if done {
        THEME_HOST.with(|h| {
            h.borrow_mut().active = None;
        });
    } else if THEME_HOST.with(|h| h.borrow().active.is_some()) {
        request_repaint_tier(RepaintTier::Continuous);
    }
}

// ================================================================================================
// 3. Blur Fade (`magicui.design/docs/components/blur-fade`)
// ================================================================================================

// ================================================================================================
// 4. Shimmer Button (`magicui.design/docs/components/shimmer-button`)
// ================================================================================================

// ================================================================================================
// 5. Kokonut UI 3D Flick Card (`flick_card`)
// ================================================================================================

#[cfg(test)]
mod magic_v06_tests {
    use super::*;

    #[test]
    fn the_theme_button_and_reveal_draw_in_every_shape() {
        let ctx = egui::Context::default();
        crate::ui::theme::apply_theme(&ctx);
        for (shape, name) in ThemeReveal::ALL {
            let points = reveal_polygon_pts(shape, pos2(50.0, 50.0), 40.0, 1.5);
            assert!(
                points.len() >= 3 && points.iter().all(|p| p.is_finite()),
                "{name}"
            );
        }
        ctx.run_ui(Default::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                for labelled in [false, true] {
                    let id = Id::unique(("test_toggler", labelled));
                    let _ = animated_theme_toggler(ui, id, true, labelled);
                }
            });
            paint_theme_reveal_overlay(&ctx);
        })
        .textures_delta
        .clear();
    }
}
