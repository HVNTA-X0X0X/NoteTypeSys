//! Magic UI (`magicui.design`) + Kokonut UI 3D Flick Card native Rust/`egui` components.
//!
//! - `paint_progressive_blur`: Multi-band cubic-eased edge blur/fade for scroll viewports
//! - `animated_theme_toggler`: NoteTypeSys `sun` <-> `moon` morph toggle with circular view-transition ripple
//! - `blur_fade`: Staggered ease-out reveal with opacity, upward drift & soft frosted halo (0% idle CPU)
//! - `shimmer_button`: Capsule primary CTA with hover/press diagonal specular shimmer sweep (0% idle CPU)
//! - `flick_card`: 3D perspective Y-axis flip card with edge thickness bevel, diagonal glass sheen & FSRS/ticket layout

use std::f32::consts::PI;

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
    pos2, vec2,
};
use notesys_design_system::kokonut::Spring1D;
use notesys_design_system::kokonut_extra::CardFlipState;
use notesys_design_system::motion::MotionPreference;

use super::icons::{IconKind, paint_icon};
use super::theme::{
    accent_color, design_palette, mono_family, semibold_family, text_muted, text_primary,
    text_secondary, token_color,
};
use crate::perf::{RepaintTier, request_repaint_tier};

#[inline]
fn motion_pref(ui: &Ui) -> MotionPreference {
    if super::motion::reduced(ui.ctx()) {
        MotionPreference::Reduced
    } else {
        MotionPreference::Full
    }
}

#[inline]
fn frame_dt(ui: &Ui) -> f32 {
    ui.input(|i| i.stable_dt).clamp(0.001, 0.033)
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let r = 1.0 - t.clamp(0.0, 1.0);
    1.0 - r * r * r
}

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
    Bottom,
    Left,
    Right,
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
            BlurEdge::Bottom => Rect::from_min_max(
                pos2(
                    viewport.left(),
                    (viewport.bottom() - d1).max(viewport.top()),
                ),
                pos2(viewport.right(), viewport.bottom() - d0),
            ),
            BlurEdge::Left => Rect::from_min_max(
                pos2(viewport.left() + d0, viewport.top()),
                pos2(
                    (viewport.left() + d1).min(viewport.right()),
                    viewport.bottom(),
                ),
            ),
            BlurEdge::Right => Rect::from_min_max(
                pos2((viewport.right() - d1).max(viewport.left()), viewport.top()),
                pos2(viewport.right() - d0, viewport.bottom()),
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
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, is_dark_now, "Toggle theme")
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
    let bg = if resp.is_pointer_button_down_on() {
        token_color(pal.surface_secondary)
    } else if resp.hovered() {
        token_color(pal.surface_secondary).gamma_multiply(0.95)
    } else {
        token_color(pal.surface_elevated)
    };
    let border_col = if resp.hovered() {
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
            if is_dark_now { "Dark" } else { "Light" },
            FontId::new(12.0, semibold_family()),
            fg,
        );
    }

    ui.ctx().data_mut(|d| d.insert_temp(id, st));
    if animating {
        request_repaint_tier(RepaintTier::Continuous);
    }
    let _ = resp.on_hover_text(if is_dark_now {
        "Switch to light mode"
    } else {
        "Switch to dark mode"
    });
    toggled
}

/// All 7 Magic UI Animated Theme Toggler reveal shapes (`magicui.design/docs/components/animated-theme-toggler`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionVariant {
    #[default]
    Circle,
    Square,
    Diamond,
    Triangle,
    Rectangle,
    Hexagon,
    Star,
}

impl TransitionVariant {
    pub const ALL: [Self; 7] = [
        Self::Circle,
        Self::Square,
        Self::Diamond,
        Self::Triangle,
        Self::Rectangle,
        Self::Hexagon,
        Self::Star,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Circle => "Circle",
            Self::Square => "Square",
            Self::Diamond => "Diamond",
            Self::Triangle => "Triangle",
            Self::Rectangle => "Rectangle",
            Self::Hexagon => "Hexagon",
            Self::Star => "Star",
        }
    }
}

/// Configurable Magic UI Animated Theme Toggler parameters (shape, duration, origin).
#[derive(Clone, Copy, Debug)]
pub struct ThemeTransitionConfig {
    pub variant: TransitionVariant,
    pub duration_s: f32,
    pub from_center: bool,
}

impl Default for ThemeTransitionConfig {
    fn default() -> Self {
        Self {
            variant: TransitionVariant::Circle,
            duration_s: 0.45,
            from_center: false,
        }
    }
}

fn theme_cfg_id() -> Id {
    Id::new("notesys_theme_transition_cfg")
}

/// Read the active Animated Theme Toggler configuration for this context.
pub fn theme_transition_config(ctx: &egui::Context) -> ThemeTransitionConfig {
    ctx.data(|d| d.get_temp::<ThemeTransitionConfig>(theme_cfg_id()))
        .unwrap_or_default()
}

/// Update the active Animated Theme Toggler configuration (shape, duration, origin).
pub fn set_theme_transition_config(ctx: &egui::Context, cfg: ThemeTransitionConfig) {
    ctx.data_mut(|d| d.insert_temp(theme_cfg_id(), cfg));
}

struct PendingThemeToggle {
    origin: Pos2,
    target_mode: u8,
    wait_frames: u8,
    cfg: ThemeTransitionConfig,
}

struct ActiveThemeReveal {
    snapshot: Option<egui::TextureHandle>,
    t: f32,
    origin: Pos2,
    max_r: f32,
    aspect: f32,
    to_dark: bool,
    variant: TransitionVariant,
    duration_s: f32,
}

#[derive(Default)]
struct ThemeTransitionHost {
    pending: Option<PendingThemeToggle>,
    active: Option<ActiveThemeReveal>,
}

thread_local! {
    static THEME_HOST: RefCell<ThemeTransitionHost> = RefCell::new(ThemeTransitionHost::default());
}

/// Returns `true` while an old-theme framebuffer screenshot is in flight for the theme toggle,
/// so `backdrop_blur` does not steal that frame's `Event::Screenshot`.
pub fn is_theme_capture_pending() -> bool {
    THEME_HOST.with(|h| h.borrow().pending.is_some())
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
    let cfg = theme_transition_config(ctx);
    let reduced = super::motion::reduced(ctx);
    THEME_HOST.with(|h| {
        let mut host = h.borrow_mut();
        host.pending = Some(PendingThemeToggle {
            origin,
            target_mode: target_mode.min(2),
            wait_frames: if reduced { 10 } else { 0 },
            cfg,
        });
    });
    if !reduced {
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }
    ctx.request_repaint();
}

/// Legacy trigger helper retained for callers & tests that want to start a reveal overlay directly.
pub fn trigger_theme_reveal(ctx: &egui::Context, origin: Pos2, to_dark: bool) {
    let cfg = theme_transition_config(ctx);
    trigger_theme_reveal_ex(ctx, origin, to_dark, cfg);
}

/// Start a theme reveal animation with explicit [`ThemeTransitionConfig`] (without waiting for capture).
pub fn trigger_theme_reveal_ex(
    ctx: &egui::Context,
    origin: Pos2,
    to_dark: bool,
    cfg: ThemeTransitionConfig,
) {
    if super::motion::reduced(ctx) {
        return;
    }
    let screen = ctx.screen_rect();
    let eff_origin = if cfg.from_center {
        screen.center()
    } else {
        origin
    };
    let max_r = (eff_origin.x - screen.left())
        .max(screen.right() - eff_origin.x)
        .hypot((eff_origin.y - screen.top()).max(screen.bottom() - eff_origin.y))
        .max(64.0);
    let aspect = (screen.width() / screen.height().max(1.0)).clamp(0.5, 3.0);
    THEME_HOST.with(|h| {
        h.borrow_mut().active = Some(ActiveThemeReveal {
            snapshot: None,
            t: 0.0,
            origin: eff_origin,
            max_r,
            aspect,
            to_dark,
            variant: cfg.variant,
            duration_s: cfg.duration_s.clamp(0.18, 1.20),
        });
    });
    request_repaint_tier(RepaintTier::Continuous);
}

/// Call near the top of `NoteSysApp::update` BEFORE `backdrop_blur::begin_frame` and `sync_theme`.
/// Consumes the captured old-theme framebuffer, flips `theme_mode` cleanly, and launches the
/// pixel-exact inverted-hole clip-path reveal.
pub fn poll_theme_reveal_capture(ctx: &egui::Context, theme_mode: &mut u8, os_dark: bool) {
    let pending_check = THEME_HOST.with(|h| h.borrow().pending.is_some());
    if !pending_check {
        return;
    }

    let shot = ctx.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });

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
        let screen = ctx.screen_rect();
        let eff_origin = if pend.cfg.from_center {
            screen.center()
        } else {
            pend.origin
        };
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
                variant: pend.cfg.variant,
                duration_s: pend.cfg.duration_s.clamp(0.18, 1.20),
            });
        });
        request_repaint_tier(RepaintTier::Continuous);
    }
    ctx.request_repaint();
}

/// Build the inner reveal polygon around `c` for any of the 7 Magic UI `TransitionVariant` shapes.
fn reveal_polygon_pts(variant: TransitionVariant, c: Pos2, r: f32, aspect: f32) -> Vec<Pos2> {
    match variant {
        TransitionVariant::Circle => {
            const N: usize = 64;
            (0..N)
                .map(|i| {
                    let a = (i as f32 / N as f32) * std::f32::consts::TAU;
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect()
        }
        TransitionVariant::Square => {
            let s = r * 1.15;
            vec![
                pos2(c.x - s, c.y - s),
                pos2(c.x + s, c.y - s),
                pos2(c.x + s, c.y + s),
                pos2(c.x - s, c.y + s),
            ]
        }
        TransitionVariant::Rectangle => {
            let hw = r * aspect.sqrt();
            let hh = r / aspect.sqrt();
            vec![
                pos2(c.x - hw, c.y - hh),
                pos2(c.x + hw, c.y - hh),
                pos2(c.x + hw, c.y + hh),
                pos2(c.x - hw, c.y + hh),
            ]
        }
        TransitionVariant::Diamond => {
            let s = r * 1.45;
            vec![
                pos2(c.x, c.y - s),
                pos2(c.x + s, c.y),
                pos2(c.x, c.y + s),
                pos2(c.x - s, c.y),
            ]
        }
        TransitionVariant::Triangle => {
            let s = r * 2.05;
            (0..3)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * (std::f32::consts::TAU / 3.0);
                    pos2(c.x + a.cos() * s, c.y + a.sin() * s)
                })
                .collect()
        }
        TransitionVariant::Hexagon => {
            let s = r * 1.25;
            (0..6)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_6 + i as f32 * (std::f32::consts::TAU / 6.0);
                    pos2(c.x + a.cos() * s, c.y + a.sin() * s)
                })
                .collect()
        }
        TransitionVariant::Star => {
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
    let screen = ctx.screen_rect();
    if screen.width() < 2.0 || screen.height() < 2.0 {
        return;
    }

    let mut done = false;
    THEME_HOST.with(|h| {
        let mut host = h.borrow_mut();
        let Some(ref mut st) = host.active else {
            return;
        };
        st.t = (st.t + dt / st.duration_s.max(0.18)).min(1.0);
        let e = ease_in_out_cubic(st.t);
        let r = (st.max_r * e).max(1.0);
        let fade = (1.0 - st.t).powf(1.25);

        let overlay = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::new("notesys_theme_reveal_layer"),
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
// 2b. Shine Border (`magicui.design/docs/components/shine-border`)
// ================================================================================================

/// Preset palettes for Magic UI Shine Border (zero `Color32::from_rgb` budget usage).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShinePreset {
    #[default]
    Ember,
    Prism,
    Monotone,
    Off,
}

impl ShinePreset {
    pub const ALL: [Self; 4] = [Self::Ember, Self::Prism, Self::Monotone, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ember => "NoteTypeSys Ember",
            Self::Prism => "Magic Prism",
            Self::Monotone => "Monotone",
            Self::Off => "Off",
        }
    }
}

/// Configuration for [`paint_shine_border`].
#[derive(Clone, Copy, Debug)]
pub struct ShineBorderConfig {
    pub preset: ShinePreset,
    pub border_width: f32,
    pub duration_s: f32,
}

impl Default for ShineBorderConfig {
    fn default() -> Self {
        Self {
            preset: ShinePreset::Ember,
            border_width: 1.5,
            duration_s: 10.0,
        }
    }
}

fn shine_cfg_id() -> Id {
    Id::new("notesys_shine_border_cfg")
}

pub fn shine_border_config(ctx: &egui::Context) -> ShineBorderConfig {
    ctx.data(|d| d.get_temp::<ShineBorderConfig>(shine_cfg_id()))
        .unwrap_or_default()
}

pub fn set_shine_border_config(ctx: &egui::Context, cfg: ShineBorderConfig) {
    ctx.data_mut(|d| d.insert_temp(shine_cfg_id(), cfg));
}

#[inline]
fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[inline]
fn lerp_rgba(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    rgba(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Pure-Rust, zero-allocation Magic UI Shine Border rendered as a single batched rounded-rect
/// perimeter ribbon `egui::Mesh`. Automatically falls back to static border in Reduced Motion.
pub fn paint_shine_border(ui: &Ui, rect: Rect, corner_radius: f32, cfg: ShineBorderConfig) {
    if cfg.preset == ShinePreset::Off || rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let pal = design_palette();
    let dark = super::theme::is_dark();
    let reduced = matches!(motion_pref(ui), MotionPreference::Reduced);

    let (c0, c1, c2) = match cfg.preset {
        ShinePreset::Ember => (
            accent_color(),
            rgba(251, 146, 60, 255),
            token_color(pal.success),
        ),
        ShinePreset::Prism => (
            rgba(160, 124, 254, 255),
            rgba(254, 143, 181, 255),
            rgba(255, 190, 123, 255),
        ),
        ShinePreset::Monotone => {
            let hi = if dark {
                Color32::from_white_alpha(220)
            } else {
                Color32::from_black_alpha(190)
            };
            let mid = if dark {
                Color32::from_white_alpha(80)
            } else {
                Color32::from_black_alpha(65)
            };
            (hi, mid, hi)
        }
        ShinePreset::Off => return,
    };

    if reduced {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(corner_radius.round().clamp(0.0, 255.0) as u8),
            Stroke::new(cfg.border_width.clamp(1.0, 3.0), c0.gamma_multiply(0.35)),
            egui::StrokeKind::Inside,
        );
        return;
    }

    // Trace exact rounded-rectangle perimeter into a fixed 64-point stack array (zero heap alloc!)
    const SEG_PER_CORNER: usize = 8;
    const N: usize = SEG_PER_CORNER * 4;
    let r = corner_radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(1.0);
    let centers = [
        pos2(rect.right() - r, rect.top() + r),    // TR
        pos2(rect.right() - r, rect.bottom() - r), // BR
        pos2(rect.left() + r, rect.bottom() - r),  // BL
        pos2(rect.left() + r, rect.top() + r),     // TL
    ];
    let start_angles = [
        -std::f32::consts::FRAC_PI_2,
        0.0,
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::PI,
    ];

    let mut outer = [Pos2::ZERO; N];
    let mut inner = [Pos2::ZERO; N];
    let bw = cfg.border_width.clamp(1.0, 3.5);
    let r_in = (r - bw).max(0.0);

    for corner in 0..4 {
        let cc = centers[corner];
        let a0 = start_angles[corner];
        for step in 0..SEG_PER_CORNER {
            let frac = step as f32 / (SEG_PER_CORNER - 1) as f32;
            let ang = a0 + frac * std::f32::consts::FRAC_PI_2;
            let (s, cs) = ang.sin_cos();
            let idx = corner * SEG_PER_CORNER + step;
            outer[idx] = pos2(cc.x + cs * r, cc.y + s * r);
            inner[idx] = pos2(cc.x + cs * r_in, cc.y + s * r_in);
        }
    }

    let now = ui.ctx().input(|i| i.time) as f32;
    let dur = cfg.duration_s.clamp(2.0, 30.0);
    let phase = (now / dur).fract();

    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(N * 2);
    mesh.indices.reserve(N * 6);

    for i in 0..N {
        let u = i as f32 / N as f32;
        // Two counter-balanced luminous lobes sweeping smoothly around the card perimeter
        let d1 = ((u - phase).rem_euclid(1.0) - 0.5).abs() * 2.0; // 0 at peak, 1 opposite
        let lobe1 = (1.0 - (1.0 - d1) * 1.9).clamp(0.0, 1.0);
        let d2 = ((u - phase - 0.5).rem_euclid(1.0) - 0.5).abs() * 2.0;
        let lobe2 = (1.0 - (1.0 - d2) * 2.4).clamp(0.0, 1.0) * 0.55;
        let intensity = (lobe1 * lobe1 + lobe2 * lobe2).clamp(0.0, 1.0);

        let grad_t = (u + phase).fract();
        let base_rgb = if grad_t < 0.5 {
            lerp_rgba(c0, c1, grad_t * 2.0)
        } else {
            lerp_rgba(c1, c2, (grad_t - 0.5) * 2.0)
        };
        let col = base_rgb.gamma_multiply(intensity * 0.92);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: outer[i],
            uv: egui::epaint::WHITE_UV,
            color: col,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: inner[i],
            uv: egui::epaint::WHITE_UV,
            color: col,
        });
    }
    for i in 0..N {
        let next = (i + 1) % N;
        let a = (i * 2) as u32;
        let b = a + 1;
        let c_i = (next * 2) as u32;
        let d = c_i + 1;
        mesh.indices.extend_from_slice(&[a, c_i, b, b, c_i, d]);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    request_repaint_tier(RepaintTier::Continuous);
}

// ================================================================================================
// 3. Blur Fade (`magicui.design/docs/components/blur-fade`)
// ================================================================================================

/// Entrance travel direction for [`blur_fade_dir`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlurFadeDirection {
    #[default]
    Up,
    Down,
    Left,
    Right,
}

/// Reset a BlurFade animation `id` so it smoothly replays on the next frame.
pub fn reset_blur_fade(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove::<f64>(id));
    request_repaint_tier(RepaintTier::Continuous);
}

/// Magic UI BlurFade entrance wrapper: staggered ease-out opacity + upward slide + soft blur halo.
/// Reaches 0% idle CPU as soon as the entrance settles.
pub fn blur_fade<R>(
    ui: &mut Ui,
    id: Id,
    delay_secs: f32,
    y_offset: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    blur_fade_dir(
        ui,
        id,
        delay_secs,
        0.36,
        y_offset,
        BlurFadeDirection::Up,
        add_contents,
    )
}

/// Full Magic UI BlurFade with directional travel (`Up | Down | Left | Right`), configurable
/// duration, staggered delay, soft multi-ring bloom/blur halo, and 0% idle CPU after settle.
pub fn blur_fade_dir<R>(
    ui: &mut Ui,
    id: Id,
    delay_secs: f32,
    duration_secs: f32,
    offset_px: f32,
    direction: BlurFadeDirection,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let reduced = matches!(motion_pref(ui), MotionPreference::Reduced);
    let now = ui.ctx().input(|i| i.time);
    let start_t = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let dur = duration_secs.clamp(0.12, 1.2);
    let elapsed = (now - start_t) as f32 - delay_secs.max(0.0);
    let raw_t = if reduced {
        1.0
    } else if elapsed <= 0.0 {
        request_repaint_tier(RepaintTier::Continuous);
        0.0
    } else if elapsed < dur {
        request_repaint_tier(RepaintTier::Continuous);
        elapsed / dur
    } else {
        1.0
    };
    let e = ease_out_cubic(raw_t);
    let rem = (1.0 - e) * offset_px.max(0.0);

    let (dx, dy) = if rem > 0.2 {
        match direction {
            BlurFadeDirection::Up => (0.0, rem),
            BlurFadeDirection::Down => (0.0, -rem),
            BlurFadeDirection::Left => (rem, 0.0),
            BlurFadeDirection::Right => (-rem, 0.0),
        }
    } else {
        (0.0, 0.0)
    };
    let mut target_rect = ui.available_rect_before_wrap();
    if dx != 0.0 || dy != 0.0 {
        target_rect = target_rect.translate(vec2(dx, dy));
    }
    let out = if dx != 0.0 || dy != 0.0 {
        let inner = ui.scope_builder(egui::UiBuilder::new().max_rect(target_rect), |ui| {
            ui.set_opacity(e.clamp(0.0, 1.0));
            add_contents(ui)
        });
        // Reserve exact settled height in parent layout so surrounding cards never jump
        ui.allocate_space(vec2(0.0, inner.response.rect.height().max(0.0)));
        inner
    } else {
        ui.scope(|ui| {
            ui.set_opacity(e.clamp(0.0, 1.0));
            add_contents(ui)
        })
    };
    if e < 0.98 && !reduced {
        let pal = design_palette();
        let blur_spread = 6.0 * (1.0 - e);
        let halo_alpha = (1.0 - e) * 0.16;
        let surf = token_color(pal.surface_primary);
        ui.painter().rect_filled(
            out.response.rect.expand(blur_spread),
            CornerRadius::same(16),
            surf.gamma_multiply(halo_alpha * 0.55),
        );
        ui.painter().rect_filled(
            out.response.rect.expand(blur_spread * 0.45),
            CornerRadius::same(12),
            surf.gamma_multiply(halo_alpha),
        );
    }
    out.inner
}

// ================================================================================================
// 4. Shimmer Button (`magicui.design/docs/components/shimmer-button`)
// ================================================================================================

#[derive(Clone, Copy, Default)]
struct ShimmerBtnState {
    beam_t: f32,
    was_hovered: bool,
}

/// Magic UI Shimmer Button: tactile capsule primary CTA with a diagonal specular beam sweep
/// triggered on hover/press (never spinning continuously while idle).
pub fn shimmer_button(
    ui: &mut Ui,
    id: Id,
    icon: Option<IconKind>,
    label: &str,
    height: f32,
) -> egui::Response {
    let dt = frame_dt(ui);
    let reduced = matches!(motion_pref(ui), MotionPreference::Reduced);
    let font_id = FontId::new(12.5, semibold_family());
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, Color32::WHITE);
    let pad_x = 14.0_f32;
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let w = (text_galley.size().x + pad_x * 2.0 + icon_w).max(height);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click());

    let mut st = ui
        .ctx()
        .data_mut(|d| d.get_temp::<ShimmerBtnState>(id).unwrap_or_default());
    let hovered = resp.hovered();
    if hovered && !st.was_hovered && !reduced {
        st.beam_t = 0.0;
    }
    st.was_hovered = hovered;
    if !reduced && (st.beam_t < 1.0 && (hovered || st.beam_t > 0.0)) {
        st.beam_t = (st.beam_t + dt / 0.55).min(1.0);
        if st.beam_t < 1.0 {
            request_repaint_tier(RepaintTier::Continuous);
        }
    } else if reduced {
        st.beam_t = 1.0;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    if ui.is_rect_visible(rect) {
        let press_scale = if resp.is_pointer_button_down_on() {
            0.97
        } else {
            1.0
        };
        let r = Rect::from_center_size(rect.center(), rect.size() * press_scale);
        let fill = if resp.is_pointer_button_down_on() {
            accent_color().gamma_multiply(0.92)
        } else if hovered {
            accent_color().lerp_to_gamma(Color32::WHITE, 0.08)
        } else {
            accent_color()
        };
        let corner = CornerRadius::same((height * 0.5).round().min(24.0) as u8);
        let p = ui.painter();
        p.rect_filled(r, corner, fill);
        p.rect_stroke(
            r,
            corner,
            Stroke::new(1.0_f32, Color32::WHITE.gamma_multiply(0.22)),
            egui::StrokeKind::Inside,
        );

        // Diagonal specular shimmer beam while hovering
        if st.beam_t > 0.0 && st.beam_t < 1.0 {
            let x_mid =
                r.left() - r.height() + (r.width() + r.height() * 2.0) * ease_out_cubic(st.beam_t);
            let bw = 22.0_f32;
            let skew = r.height() * 0.45;
            let poly = vec![
                pos2(x_mid - bw * 0.5, r.bottom()),
                pos2(x_mid + bw * 0.5, r.bottom()),
                pos2(x_mid + bw * 0.5 + skew, r.top()),
                pos2(x_mid - bw * 0.5 + skew, r.top()),
            ];
            let clipped = p.with_clip_rect(r);
            clipped.add(Shape::convex_polygon(
                poly,
                Color32::WHITE.gamma_multiply(0.24),
                Stroke::NONE,
            ));
        }

        let content_w = text_galley.size().x + icon_w;
        let mut cx = r.center().x - content_w * 0.5;
        if let Some(ic) = icon {
            paint_icon(
                p,
                Rect::from_center_size(pos2(cx + 6.0, r.center().y), Vec2::splat(13.0)),
                ic,
                Color32::WHITE,
            );
            cx += icon_w;
        }
        p.galley(
            pos2(cx, r.center().y - text_galley.size().y * 0.5),
            text_galley,
            Color32::WHITE,
        );
    }
    resp
}

// ================================================================================================
// 5. Kokonut UI 3D Flick Card (`flick_card`)
// ================================================================================================

pub struct FlickCardData<'a> {
    pub eyebrow: &'a str,
    pub badge: &'a str,
    pub category: &'a str,
    pub title: &'a str,
    pub meta_left_label: &'a str,
    pub meta_left_val: &'a str,
    pub meta_right_label: &'a str,
    pub meta_right_val: &'a str,
    pub footer_left_label: &'a str,
    pub footer_left_val: &'a str,
    pub footer_right: &'a str,
    pub back_header: &'a str,
    pub back_serial: &'a str,
    pub back_body: &'a str,
    pub back_stats: [(&'a str, &'a str); 4],
    pub back_footer: &'a str,
}

fn perspective_quad_points(rect: Rect, angle_rad: f32) -> [Pos2; 4] {
    let cos_a = angle_rad.cos();
    let sin_a = angle_rad.sin();
    let half_w = (rect.width() * 0.5) * cos_a.abs().max(0.06);
    let half_h = rect.height() * 0.5;
    let tilt = 0.055 * sin_a;
    let left_scale = (1.0 - tilt).max(0.85);
    let right_scale = (1.0 + tilt).max(0.85);
    let cx = rect.center().x;
    let cy = rect.center().y;
    let tl = pos2(cx - half_w, cy - half_h * left_scale);
    let tr = pos2(cx + half_w, cy - half_h * right_scale);
    let br = pos2(cx + half_w, cy + half_h * right_scale);
    let bl = pos2(cx - half_w, cy + half_h * left_scale);
    [tl, tr, br, bl]
}

fn paint_dashed_hline(painter: &egui::Painter, x0: f32, x1: f32, y: f32, color: Color32) {
    let dash = 5.0_f32;
    let gap = 4.0_f32;
    let mut x = x0;
    while x < x1 {
        let nx = (x + dash).min(x1);
        painter.line_segment([pos2(x, y), pos2(nx, y)], Stroke::new(1.0_f32, color));
        x += dash + gap;
    }
}

/// Interactive 3D perspective Flick Card matching Kokonut UI's card-flip aesthetic:
/// click or horizontal flick/drag to flip with physical edge bevel and diagonal glass sheen.
pub fn flick_card(
    ui: &mut Ui,
    id: Id,
    flipped: &mut bool,
    data: &FlickCardData<'_>,
    width: f32,
    height: f32,
) -> bool {
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<CardFlipState>(id).unwrap_or_default());
    if state.flipped != *flipped && state.angle.v.abs() < 0.02 {
        state.flipped = *flipped;
        state.angle.target = if *flipped { 1.0 } else { 0.0 };
    }

    let (outer, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let mut toggled = false;
    if resp.clicked() || (resp.drag_stopped() && resp.drag_delta().x.abs() > 14.0) {
        state.toggle();
        *flipped = state.flipped;
        toggled = true;
    }
    if state.step(dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    let progress = state.angle.x.clamp(0.0, 1.0);
    let theta = progress * PI;
    let cos_a = theta.cos();
    let sin_a = theta.sin().abs();
    let is_back = state.shows_back();
    let pal = design_palette();
    let surface_front = token_color(pal.surface_primary);
    let surface_back = token_color(pal.surface_secondary);
    let face_col = if is_back { surface_back } else { surface_front };
    let border_col = if is_back {
        accent_color().gamma_multiply(0.45)
    } else {
        token_color(pal.border_subtle)
    };

    let p = ui.painter();
    let [tl, tr, br, bl] = perspective_quad_points(outer, theta);

    // Subtle soft drop shadow beneath elevated 3D card
    let shadow_shift = vec2(0.0, 6.0);
    p.add(Shape::convex_polygon(
        vec![
            tl + shadow_shift,
            tr + shadow_shift,
            br + shadow_shift,
            bl + shadow_shift,
        ],
        Color32::BLACK.gamma_multiply(0.18 * cos_a.abs().max(0.25)),
        Stroke::NONE,
    ));

    // Physical 3D card edge thickness bevel visible during mid-flip
    let edge_px = 7.0 * sin_a;
    if edge_px > 0.6 {
        let edge_col = face_col.lerp_to_gamma(Color32::WHITE, 0.14);
        if cos_a >= 0.0 {
            let e_tl = pos2(tl.x - edge_px, tl.y);
            let e_bl = pos2(bl.x - edge_px, bl.y);
            p.add(Shape::convex_polygon(
                vec![e_tl, tl, bl, e_bl],
                edge_col,
                Stroke::NONE,
            ));
        } else {
            let e_tr = pos2(tr.x + edge_px, tr.y);
            let e_br = pos2(br.x + edge_px, br.y);
            p.add(Shape::convex_polygon(
                vec![tr, e_tr, e_br, br],
                edge_col,
                Stroke::NONE,
            ));
        }
    }

    // Face body (rounded when nearly flat, perspective quad while rotating)
    let card_rect = Rect::from_min_max(
        pos2(tl.x.min(bl.x), tl.y.min(tr.y)),
        pos2(tr.x.max(br.x), br.y.max(bl.y)),
    );
    if sin_a < 0.12 {
        p.rect(
            card_rect,
            CornerRadius::same(16),
            face_col,
            Stroke::new(1.0_f32, border_col),
            egui::StrokeKind::Inside,
        );
    } else {
        p.add(Shape::convex_polygon(
            vec![tl, tr, br, bl],
            face_col,
            Stroke::new(1.0_f32, border_col),
        ));
    }

    // Diagonal glass specular sheen sweeping during rotation or hover
    if sin_a > 0.08 {
        let sheen_x = card_rect.left() + card_rect.width() * (0.2 + 0.55 * progress);
        let sw = (card_rect.width() * 0.24).max(16.0);
        let sheen_poly = vec![
            pos2(sheen_x - sw * 0.5, card_rect.bottom()),
            pos2(sheen_x + sw * 0.5, card_rect.bottom()),
            pos2(
                (sheen_x + sw * 0.85).min(card_rect.right()),
                card_rect.top(),
            ),
            pos2((sheen_x - sw * 0.15).max(card_rect.left()), card_rect.top()),
        ];
        p.with_clip_rect(card_rect).add(Shape::convex_polygon(
            sheen_poly,
            Color32::WHITE.gamma_multiply(0.08 * sin_a),
            Stroke::NONE,
        ));
    }

    // Card typography & interior content (fades cleanly near 90° edge-on)
    let content_alpha = ((cos_a.abs() - 0.18) / 0.82).clamp(0.0, 1.0);
    if content_alpha > 0.04 && card_rect.width() > 48.0 {
        let inner = card_rect.shrink2(vec2(20.0 * cos_a.abs().max(0.2), 18.0));
        let cp = p.with_clip_rect(card_rect.shrink(4.0));
        let fg_main = text_primary().gamma_multiply(content_alpha);
        let fg_sec = text_secondary().gamma_multiply(content_alpha);
        let fg_muted = text_muted().gamma_multiply(content_alpha);
        let acc = accent_color().gamma_multiply(content_alpha);

        if !is_back {
            // Front Face
            cp.text(
                pos2(inner.left(), inner.top() + 8.0),
                Align2::LEFT_CENTER,
                data.eyebrow,
                FontId::new(11.0, mono_family()),
                fg_muted,
            );
            let badge_rect =
                Rect::from_min_size(pos2(inner.right() - 44.0, inner.top()), vec2(44.0, 22.0));
            cp.rect_filled(badge_rect, CornerRadius::same(8), acc);
            cp.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                data.badge,
                FontId::new(11.0, semibold_family()),
                Color32::WHITE.gamma_multiply(content_alpha),
            );

            cp.text(
                pos2(inner.left(), inner.top() + 44.0),
                Align2::LEFT_CENTER,
                data.category,
                FontId::new(12.0, semibold_family()),
                acc,
            );
            let title_galley = cp.layout(
                data.title.to_owned(),
                FontId::new(20.0, semibold_family()),
                fg_main,
                inner.width().max(80.0),
            );
            cp.galley(
                pos2(inner.left(), inner.top() + 60.0),
                title_galley,
                fg_main,
            );

            let meta_y = inner.bottom() - 96.0;
            let col2_x = inner.left() + inner.width() * 0.52;
            cp.text(
                pos2(inner.left(), meta_y),
                Align2::LEFT_CENTER,
                data.meta_left_label,
                FontId::proportional(11.0),
                fg_muted,
            );
            cp.text(
                pos2(inner.left(), meta_y + 18.0),
                Align2::LEFT_CENTER,
                data.meta_left_val,
                FontId::new(13.5, semibold_family()),
                fg_main,
            );
            cp.text(
                pos2(col2_x, meta_y),
                Align2::LEFT_CENTER,
                data.meta_right_label,
                FontId::proportional(11.0),
                fg_muted,
            );
            cp.text(
                pos2(col2_x, meta_y + 18.0),
                Align2::LEFT_CENTER,
                data.meta_right_val,
                FontId::new(13.5, semibold_family()),
                fg_main,
            );

            paint_dashed_hline(
                &cp,
                inner.left(),
                inner.right(),
                inner.bottom() - 52.0,
                token_color(pal.border_subtle).gamma_multiply(content_alpha),
            );

            cp.text(
                pos2(inner.left(), inner.bottom() - 32.0),
                Align2::LEFT_CENTER,
                data.footer_left_label,
                FontId::proportional(11.0),
                fg_muted,
            );
            cp.text(
                pos2(inner.left(), inner.bottom() - 14.0),
                Align2::LEFT_CENTER,
                data.footer_left_val,
                FontId::new(13.0, semibold_family()),
                fg_main,
            );
            cp.text(
                pos2(inner.right(), inner.bottom() - 14.0),
                Align2::RIGHT_CENTER,
                data.footer_right,
                FontId::new(11.5, mono_family()),
                fg_sec,
            );
        } else {
            // Back Face
            cp.text(
                pos2(inner.left(), inner.top() + 8.0),
                Align2::LEFT_CENTER,
                data.back_header,
                FontId::new(11.0, mono_family()),
                acc,
            );
            cp.text(
                pos2(inner.right(), inner.top() + 8.0),
                Align2::RIGHT_CENTER,
                data.back_serial,
                FontId::new(11.0, mono_family()),
                fg_muted,
            );

            let body_galley = cp.layout(
                data.back_body.to_owned(),
                FontId::new(17.5, semibold_family()),
                fg_main,
                inner.width().max(80.0),
            );
            let body_y =
                (inner.center().y - body_galley.size().y * 0.5 - 16.0).max(inner.top() + 34.0);
            cp.galley(pos2(inner.left(), body_y), body_galley, fg_main);

            let stats_y = inner.bottom() - 78.0;
            let col_w = inner.width() / 4.0;
            for (idx, (lbl, val)) in data.back_stats.iter().enumerate() {
                let cx = inner.left() + col_w * (idx as f32 + 0.5);
                cp.text(
                    pos2(cx, stats_y),
                    Align2::CENTER_CENTER,
                    *lbl,
                    FontId::proportional(11.0),
                    fg_muted,
                );
                cp.text(
                    pos2(cx, stats_y + 18.0),
                    Align2::CENTER_CENTER,
                    *val,
                    FontId::new(13.5, semibold_family()),
                    fg_main,
                );
            }

            cp.hline(
                inner.left()..=inner.right(),
                inner.bottom() - 36.0,
                Stroke::new(
                    1.0_f32,
                    token_color(pal.border_subtle).gamma_multiply(content_alpha),
                ),
            );
            cp.text(
                pos2(inner.left(), inner.bottom() - 16.0),
                Align2::LEFT_CENTER,
                data.back_footer,
                FontId::proportional(11.5),
                fg_muted,
            );
        }
    }

    let _ = Mesh::default(); // keep Mesh import clean for future custom quad shaders
    toggled
}

#[cfg(test)]
mod magic_v06_tests {
    use super::*;

    #[test]
    fn theme_toggler_variants_shine_border_and_blur_fade_render_cleanly() {
        assert_eq!(TransitionVariant::ALL.len(), 7);
        assert_eq!(ShinePreset::ALL.len(), 4);
        let ctx = egui::Context::default();
        crate::ui::theme::apply_theme(&ctx);
        for v in TransitionVariant::ALL {
            set_theme_transition_config(
                &ctx,
                ThemeTransitionConfig {
                    variant: v,
                    duration_s: 0.4,
                    from_center: v == TransitionVariant::Star,
                },
            );
            trigger_theme_reveal(&ctx, pos2(120.0, 80.0), true);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = animated_theme_toggler(
                        ui,
                        Id::new(("test_toggler", v.label())),
                        true,
                        false,
                    );
                    let _ = animated_theme_toggler(
                        ui,
                        Id::new(("test_toggler_lbl", v.label())),
                        false,
                        true,
                    );
                    blur_fade_dir(
                        ui,
                        Id::new(("test_bf", v.label())),
                        0.0,
                        0.3,
                        8.0,
                        BlurFadeDirection::Up,
                        |ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(160.0, 96.0), Sense::hover());
                            paint_shine_border(ui, r, 16.0, ShineBorderConfig::default());
                        },
                    );
                });
                paint_theme_reveal_overlay(ctx);
            });
        }
    }
}
