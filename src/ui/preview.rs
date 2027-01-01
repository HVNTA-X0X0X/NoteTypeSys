//! Live previews: wherever the user makes a visual choice, show the result.
//!
//! Pen, highlighter and eraser previews feed a synthetic stroke through the *real* stroke
//! renderer (`engine::smoothing`), so what the popover shows is exactly what the page will draw:
//! the same pressure curve, tilt model, nib profile and taper.

use crate::ui::spoken::Tip as _;
use egui::{
    Align2, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Stroke as EStroke, StrokeKind, Ui,
    Vec2,
};

use crate::engine::eraser::EraserMode;
use crate::engine::input::{PressureCurve, map_pressure};
use crate::engine::smoothing::paint_stroke_uncached;
use crate::model::document::{Page, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{PenTool, RgbaColor, Stroke, StrokeSample};

/// Width of the preview path in page millimetres; the painter scales it to fit.
const PATH_MM: f32 = 60.0;
const PATH_H_MM: f32 = 18.0;

/// Everything that changes how a pen stroke looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenPreview {
    pub tool: PenTool,
    pub color: RgbaColor,
    pub width_mm: f32,
    pub curve: PressureCurve,
    pub pressure_enabled: bool,
    /// Simulated pen tilt in degrees (0 = upright, 60 = lying on its side).
    pub tilt_deg: f32,
    /// 0..=1. Applied to the colour's alpha.
    pub opacity: f32,
    /// Which built-in textured pencil/wash grade to preview (with `tool: Pencil`).
    pub pencil_grade: crate::engine::graphite::PencilGrade,
    /// An imported Procreate brush (with `tool: Pencil`).
    pub brush: Option<uuid::Uuid>,
}

impl PenPreview {
    /// Raw (pre-curve) pressure of a natural stroke: light touch, firm middle, easing off.
    pub fn raw_pressure(t: f32) -> f32 {
        let rise = (t / 0.42).clamp(0.0, 1.0);
        let fall = ((1.0 - t) / 0.58).clamp(0.0, 1.0);
        let shape = rise.min(1.0) * fall.powf(0.6);
        (0.08 + 0.92 * shape).clamp(0.0, 1.0)
    }

    /// The synthetic stroke: an unhurried S-curve with 64 samples.
    pub fn stroke(&self) -> Stroke {
        let samples = self.build_samples();
        let mut color = self.color;
        color.a = ((color.a as f32) * self.opacity.clamp(0.0, 1.0)).round() as u8;
        let mut s = Stroke::new(self.tool, color, self.width_mm, samples);
        s.pencil_grade = self.pencil_grade;
        s.brush = self.brush;
        // `Stroke::new` normalises highlighter alpha; keep the user's opacity choice.
        if self.tool.is_highlighter() {
            s.color.a = ((self.color.a as f32) * self.opacity.clamp(0.0, 1.0)).round() as u8;
        }
        s
    }

    fn build_samples(&self) -> Vec<StrokeSample> {
        let n = 64;
        let az = std::f32::consts::FRAC_PI_4;
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                StrokeSample {
                    x: 2.0 + t * (PATH_MM - 4.0),
                    y: PATH_H_MM * 0.5
                        + (t * std::f32::consts::TAU * 0.95).sin() * PATH_H_MM * 0.32,
                    pressure: map_pressure(
                        Self::raw_pressure(t),
                        self.curve,
                        self.pressure_enabled,
                    ),
                    tilt_x: self.tilt_deg * az.cos(),
                    tilt_y: self.tilt_deg * az.sin(),
                    timestamp_ms: (i as u64) * 12,
                    twist: 0.0,
                }
            })
            .collect()
    }

    fn stroke_cached(&self) -> std::sync::Arc<Stroke> {
        use std::cell::RefCell;
        type PreviewKey = (
            PenTool,
            RgbaColor,
            u32,
            PressureCurve,
            bool,
            u32,
            u32,
            crate::engine::graphite::PencilGrade,
            Option<uuid::Uuid>,
        );
        thread_local! {
            static CACHE: RefCell<std::collections::VecDeque<(PreviewKey, std::sync::Arc<Stroke>)>> = const { RefCell::new(std::collections::VecDeque::new()) };
        }
        let key: PreviewKey = (
            self.tool,
            self.color,
            self.width_mm.to_bits(),
            self.curve,
            self.pressure_enabled,
            self.tilt_deg.to_bits(),
            self.opacity.to_bits(),
            self.pencil_grade,
            self.brush,
        );
        CACHE.with(|c| {
            let mut list = c.borrow_mut();
            if let Some(pos) = list.iter().position(|(k, _)| *k == key)
                && let Some(item) = list.remove(pos)
            {
                let arc = item.1.clone();
                list.push_back(item);
                return arc;
            }
            let arc = std::sync::Arc::new(self.stroke());
            if list.len() >= 16 {
                list.pop_front();
            }
            list.push_back((key, arc.clone()));
            arc
        })
    }

    #[cfg(test)]
    /// Half-width in mm at normalised position `t` (what the renderer will use at that sample).
    pub fn half_width_at(&self, t: f32) -> f32 {
        let s = self.stroke();
        let i = ((t * (s.samples.len() - 1) as f32).round() as usize).min(s.samples.len() - 1);
        crate::engine::smoothing::compute_sample_radius_mm(s.tool, s.base_width_mm, &s.samples, i)
    }
}

/// Paper behind a preview: the page colour with faint ruling, so ink contrast is judged on the
/// real surface.
pub fn paint_preview_paper(painter: &Painter, rect: Rect, theme: PaperTheme, radius: u8) {
    painter.rect_filled(rect, radius, theme.bg_color().to_egui());
    let line = theme.line_color().to_egui();
    let mut y = rect.top() + 16.0;
    while y < rect.bottom() - 4.0 {
        painter.hline(
            rect.left() + 8.0..=rect.right() - 8.0,
            y,
            EStroke::new(1.0_f32, line),
        );
        y += 16.0;
    }
    painter.rect_stroke(
        rect,
        radius,
        EStroke::new(1.0_f32, Color32::from_black_alpha(28)),
        StrokeKind::Inside,
    );
}

/// Interactive spring + live pressure-wave pen preview for tool popovers.
pub fn paint_pen_preview_animated(ui: &mut Ui, rect: Rect, p: &PenPreview, theme: PaperTheme) {
    let id = ui.scope_id().with(("pen_preview_anim", p.tool.label()));
    let w_anim = crate::ui::motion::spring_to(ui.ctx(), id.with("w"), p.width_mm, 0.16, 0.96);
    let o_anim = crate::ui::motion::spring_to(ui.ctx(), id.with("o"), p.opacity, 0.14, 0.96);
    let mut anim_p = *p;
    anim_p.width_mm = w_anim;
    anim_p.opacity = o_anim;
    let reduced_m = crate::ui::motion::reduced(ui.ctx());
    let phase = if p.pressure_enabled && !reduced_m {
        let t = ui.input(|i| i.time) as f32;
        crate::perf::request_repaint_after(std::time::Duration::from_millis(32));
        (t * 1.4).sin() * 0.5 + 0.5
    } else {
        0.5
    };
    let scale = 1.0
        + crate::ui::motion::spring_to(
            ui.ctx(),
            id.with("chg"),
            (w_anim - p.width_mm).abs().min(0.4),
            0.14,
            0.96,
        ) * 0.04;
    paint_pen_preview_with_phase(ui.painter(), rect, &anim_p, theme, phase, scale);
}

fn paint_pen_preview_with_phase(
    painter: &Painter,
    rect: Rect,
    p: &PenPreview,
    theme: PaperTheme,
    phase: f32,
    scale: f32,
) {
    let bg = if theme.dark_paper() {
        Color32::from_rgb(32, 34, 38)
    } else {
        theme.bg_color().to_egui()
    };
    painter.rect_filled(rect, 8, bg);
    painter.rect_stroke(
        rect,
        8,
        EStroke::new(1.0_f32, Color32::from_black_alpha(24)),
        StrokeKind::Inside,
    );
    let stroke = p.stroke_cached();
    let px_per_mm =
        ((rect.width() - 32.0).min((rect.height() - 12.0) * PATH_MM / PATH_H_MM) / PATH_MM) * scale;
    let origin = Pos2::new(
        rect.center().x - PATH_MM * px_per_mm * 0.5,
        rect.center().y - PATH_H_MM * px_per_mm * 0.5,
    );
    paint_stroke_uncached(
        &painter.with_clip_rect(rect),
        &stroke,
        origin,
        px_per_mm,
        false,
    );
    if p.pressure_enabled && stroke.samples.len() > 4 {
        let idx = ((phase * (stroke.samples.len() - 1) as f32).round() as usize)
            .min(stroke.samples.len() - 1);
        let sm = stroke.samples[idx];
        let pt = Pos2::new(origin.x + sm.x * px_per_mm, origin.y + sm.y * px_per_mm);
        let col = Color32::from_rgb(p.color.r, p.color.g, p.color.b);
        let r = (p.width_mm * px_per_mm * (0.45 + 0.55 * sm.pressure)).clamp(2.5, 9.0);
        painter.circle_stroke(pt, r + 2.5, EStroke::new(1.2_f32, col.gamma_multiply(0.35)));
    }
}

/// A rendered sample stroke of an imported brush, kept as a texture so a list of brushes costs one
/// upload each, not a re-render per frame.
#[derive(Clone)]
pub struct BrushThumb {
    tex: egui::TextureHandle,
    /// Where the rendered stroke sits, in raster pixels, relative to the path origin.
    rect: Rect,
    /// Size of the whole preview path in raster pixels.
    path: egui::Vec2,
}

/// The sample stroke of `brush` (dark ink), rendered once per brush and cached on the context.
pub fn brush_thumb(ctx: &egui::Context, brush: uuid::Uuid) -> Option<BrushThumb> {
    let key = egui::Id::unique(("brush_thumb", brush));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<BrushThumb>>(key)) {
        return t;
    }
    // Rendering a brush takes a moment: at most one new thumbnail per frame, the rest follow.
    let pass = ctx.cumulative_pass_nr();
    let budget_id = egui::Id::unique("brush_thumb_budget");
    if ctx.data(|d| d.get_temp::<u64>(budget_id)) == Some(pass) {
        ctx.request_repaint();
        return None;
    }
    ctx.data_mut(|d| d.insert_temp(budget_id, pass));
    const PPM: f32 = 5.0;
    let pv = PenPreview {
        tool: PenTool::Pencil,
        color: RgbaColor::rgb(24, 26, 34),
        width_mm: 2.4,
        curve: PressureCurve::Linear,
        pressure_enabled: true,
        tilt_deg: 0.0,
        opacity: 1.0,
        pencil_grade: crate::engine::graphite::PencilGrade::Hb,
        brush: Some(brush),
    };
    let stroke = pv.stroke();
    let out = crate::engine::smoothing::pencil_raster(
        &stroke,
        &stroke.samples,
        Color32::from_rgb(24, 26, 34),
        PPM,
    )
    .and_then(|(r, rect)| {
        let img = crate::engine::pdf_view::safe_color_image_rgba([r.width, r.height], &r.rgba)?;
        let tex = crate::engine::pdf_view::safe_load_texture(
            ctx,
            format!("brush-thumb-{brush}"),
            img,
            egui::TextureOptions::LINEAR,
        )?;
        Some(BrushThumb {
            tex,
            rect,
            path: egui::Vec2::new(PATH_MM * PPM, PATH_H_MM * PPM),
        })
    });
    ctx.data_mut(|d| d.insert_temp(key, out.clone()));
    out
}

/// Paint a brush's sample stroke on a light card filling `rect`.
pub fn paint_brush_thumb(
    painter: &Painter,
    rect: Rect,
    thumb: Option<&BrushThumb>,
    selected: bool,
) {
    painter.rect_filled(rect, 6, Color32::from_rgb(248, 247, 242));
    if let Some(t) = thumb {
        let s = ((rect.width() - 8.0) / t.path.x).min((rect.height() - 4.0) / t.path.y);
        let origin = rect.center() - t.path * s * 0.5;
        let dest = Rect::from_min_size(origin + t.rect.min.to_vec2() * s, t.rect.size() * s);
        painter.with_clip_rect(rect).image(
            t.tex.id(),
            dest,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            crate::i18n::say("no preview"),
            egui::FontId::proportional(11.0),
            Color32::from_gray(140),
        );
    }
    painter.rect_stroke(
        rect,
        6,
        EStroke::new(
            if selected { 2.0_f32 } else { 1.0_f32 },
            if selected {
                super::theme::accent_color()
            } else {
                Color32::from_black_alpha(28)
            },
        ),
        StrokeKind::Inside,
    );
}

/// Eraser preview: a patch of ink with the eraser circle at its true size and mode behaviour.
pub fn paint_eraser_preview(
    painter: &Painter,
    rect: Rect,
    radius_mm: f32,
    mode: EraserMode,
    theme: PaperTheme,
) {
    paint_preview_paper(painter, rect, theme, 8);
    let clip = painter.with_clip_rect(rect);
    let px_per_mm = (rect.width() - 24.0) / PATH_MM;
    let origin = Pos2::new(
        rect.left() + 12.0,
        rect.center().y - PATH_H_MM * px_per_mm * 0.5,
    );
    let pen_ink = if theme.dark_paper() {
        Color32::from_rgb(236, 238, 246)
    } else {
        crate::ui::theme::INK_DEFAULT
    };
    let centre = rect.center();
    let r = radius_mm * px_per_mm;

    // Two ink strokes and a highlighter bar, as polylines in screen space.
    let wave = |amp: f32, phase: f32, y0: f32| -> Vec<Pos2> {
        (0..=48)
            .map(|i| {
                let t = i as f32 / 48.0;
                Pos2::new(
                    origin.x + t * (PATH_MM - 0.0) * px_per_mm,
                    origin.y + (y0 + (t * 14.0 + phase).sin() * amp) * px_per_mm,
                )
            })
            .collect()
    };
    let ink_a = wave(2.2, 0.0, 5.0);
    let ink_b = wave(1.6, 1.4, 13.0);
    let bar = [
        Pos2::new(origin.x + 4.0 * px_per_mm, origin.y + 9.0 * px_per_mm),
        Pos2::new(
            origin.x + (PATH_MM - 4.0) * px_per_mm,
            origin.y + 9.0 * px_per_mm,
        ),
    ];
    let hl = Color32::from_rgba_unmultiplied(255, 204, 0, 120);
    let inside = |p: Pos2| (p - centre).length() <= r;

    // Highlighter first (it sits behind ink). Drawn as non-overlapping 2 px slices so the
    // translucent colour never double-darkens where segments would meet.
    let hl_h = 5.0 * px_per_mm;
    let (x0, x1) = (bar[0].x, bar[1].x);
    let mut x = x0;
    while x < x1 {
        let slice = Rect::from_min_max(
            Pos2::new(x, bar[0].y - hl_h * 0.5),
            Pos2::new((x + 2.0).min(x1), bar[0].y + hl_h * 0.5),
        );
        let nearest = Pos2::new(
            centre.x.clamp(slice.left(), slice.right()),
            centre.y.clamp(slice.top(), slice.bottom()),
        );
        let erased = matches!(mode, EraserMode::Precision | EraserMode::HighlighterOnly)
            && (nearest - centre).length() <= r;
        if !erased {
            clip.rect_filled(slice, 0.0, hl);
        }
        x += 2.0;
    }
    for (pts, k) in [(&ink_a, 0), (&ink_b, 1)] {
        let touched = pts.iter().any(|p| inside(*p));
        for seg in pts.windows(2) {
            let seg_in = inside(seg[0]) || inside(seg[1]);
            match mode {
                EraserMode::Precision if seg_in => {}
                EraserMode::WholeStroke if touched => {
                    // The whole stroke is about to go: ghost it.
                    clip.line_segment(
                        [seg[0], seg[1]],
                        EStroke::new(2.0_f32, pen_ink.gamma_multiply(0.25)),
                    );
                }
                _ => {
                    clip.line_segment(
                        [seg[0], seg[1]],
                        EStroke::new(2.0 + k as f32 * 0.4, pen_ink),
                    );
                }
            }
        }
    }
    // The eraser itself.
    clip.circle_filled(
        centre,
        r,
        Color32::from_white_alpha(if theme.dark_paper() { 28 } else { 150 }),
    );
    clip.circle_stroke(
        centre,
        r,
        EStroke::new(1.5_f32, crate::ui::theme::accent_color()),
    );
    // Size label on a chip so ruling never strikes through it.
    let label = crate::i18n::fill("{} mm", &[&format_args!("{:.1}", radius_mm * 2.0)]);
    let chip = Rect::from_min_size(
        Pos2::new(rect.left() + 8.0, rect.bottom() - 28.0),
        Vec2::new(60.0, 20.0),
    );
    clip.rect_filled(chip, 8, theme.bg_color().to_egui());
    clip.rect_stroke(
        chip,
        8,
        EStroke::new(1.0_f32, Color32::from_black_alpha(28)),
        StrokeKind::Inside,
    );
    clip.text(
        chip.center(),
        Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.0),
        Color32::from_gray(if theme.dark_paper() { 190 } else { 100 }),
    );
}

// ---------------------------------------------------------------------------------------------
// Paper templates
// ---------------------------------------------------------------------------------------------

/// Paint a template exactly as the canvas will, scaled so the page is `rect.width()` wide.
pub fn paint_template_art(
    painter: &Painter,
    rect: Rect,
    template: PaperTemplate,
    theme: PaperTheme,
    size: PaperSize,
    landscape: bool,
) {
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    let mut page = Page::new(size, template, theme);
    page.set_landscape(landscape);
    let (w_mm, _) = page.effective_dimensions_mm();
    let bg = theme.bg_color().to_egui();
    painter.rect_filled(rect, 4, bg);
    let clip = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    crate::ui::canvas::paint_page_template(&clip, &page, rect, rect.width() / w_mm.max(1.0));
    // White paper on a white sheet needs an edge.
    painter.rect_stroke(
        rect,
        4,
        EStroke::new(1.0_f32, Color32::from_black_alpha(26)),
        StrokeKind::Inside,
    );
}

/// Height of a page card of width `w` for `size`.
pub fn card_height(size: PaperSize, w: f32, landscape: bool) -> f32 {
    let (pw, ph) = size.dimensions_mm();
    let (pw, ph) = if landscape { (ph, pw) } else { (pw, ph) };
    (w * ph / pw.max(1.0)).round()
}

/// The three paper tones as selectable swatches. Returns true when the selection changed.
pub fn theme_chips(ui: &mut Ui, theme: &mut PaperTheme) -> bool {
    let mut changed = false;
    let gap = 8.0;
    // The colour wells stand next to the three papers, or below them in a narrow panel.
    let wide = ui.available_width() > 560.0;
    let room = if wide { 330.0 } else { ui.available_width() };
    let chip_w = ((room - 2.0 * gap) / 3.0).floor().max(56.0);
    let wells = |ui: &mut Ui, theme: &mut PaperTheme| {
        let mut bg = theme.bg_color();
        let mut fg = theme.line_color();
        let picked = color_pair(
            ui,
            crate::i18n::say("Background"),
            &mut bg,
            crate::i18n::say("Ruling"),
            &mut fg,
        );
        if picked {
            *theme = PaperTheme::Custom {
                background: bg,
                foreground: fg,
            };
        }
        picked
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for t in PaperTheme::ALL {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(chip_w, 32.0), Sense::click());
            let selected = *theme == t;
            let p = ui.painter();
            let fill = t.bg_color().to_egui();
            let line = t.line_color().to_egui();
            p.rect_filled(rect, 16, fill);
            p.rect_stroke(
                rect,
                16,
                EStroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected {
                        crate::ui::theme::accent_color()
                    } else {
                        Color32::TRANSPARENT
                    },
                ),
                StrokeKind::Inside,
            );
            p.hline(
                rect.left() + 12.0..=rect.right() - 12.0,
                rect.bottom() - 8.0,
                EStroke::new(1.0_f32, line),
            );
            let ink = if t.dark_paper() {
                Color32::from_gray(225)
            } else {
                Color32::from_gray(50)
            };
            p.text(
                Pos2::new(rect.center().x, rect.center().y - 3.0),
                Align2::CENTER_CENTER,
                crate::i18n::say(t.label()),
                egui::FontId::proportional(12.5),
                ink,
            );
            if resp.clicked() && !selected {
                *theme = t;
                changed = true;
            }
        }
        if wide {
            ui.add_space(gap);
            changed |= wells(ui, theme);
        }
    });
    if !wide {
        changed |= wells(ui, theme);
    }
    changed
}

pub fn color_pair(
    ui: &mut Ui,
    label: &str,
    first: &mut RgbaColor,
    other: &str,
    second: &mut RgbaColor,
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (name, color) in [(label, first), (other, second)] {
            ui.label(name);
            let mut rgb = [color.r, color.g, color.b];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                *color = RgbaColor::rgb(rgb[0], rgb[1], rgb[2]);
                changed = true;
            }
        }
    });
    changed
}

/// Orientation switch shown above a gallery.
pub fn orientation_toggle(ui: &mut Ui, landscape: &mut bool) -> bool {
    let mut v = *landscape as u8;
    let changed = crate::ui::widgets::segmented(
        ui,
        &mut v,
        &[
            (0u8, crate::i18n::say("Portrait")),
            (1, crate::i18n::say("Landscape")),
        ],
    );
    *landscape = v == 1;
    changed
}

/// Category tabs, a grid of live template cards for the chosen category, hover-to-zoom.
/// Returns true when the selection changed.
pub fn template_gallery(
    ui: &mut Ui,
    template: &mut PaperTemplate,
    theme: PaperTheme,
    size: PaperSize,
    landscape: bool,
) -> bool {
    use crate::model::templates::TemplateCategory;
    use crate::ui::theme::{accent_color, text_primary, text_secondary};
    let mut changed = false;
    // The category tab is remembered per gallery, and follows the selection on first show.
    let cat_id = ui.scope_id().with("template_category");
    let mut cat: TemplateCategory = ui
        .data(|d| d.get_temp(cat_id))
        .unwrap_or_else(|| template.category());
    let find_id = cat_id.with("find");
    let mut find: String = ui.data(|d| d.get_temp(find_id)).unwrap_or_default();
    let width = ui.available_width().min(720.0);
    ui.add(
        egui::TextEdit::singleline(&mut find)
            .desired_width(width - 16.0)
            .margin(egui::Margin::symmetric(8, 8))
            .hint_text(crate::i18n::fill(
                "Search {} papers",
                &[&(PaperTemplate::ALL.len())],
            )),
    );
    ui.data_mut(|d| d.insert_temp(find_id, find.clone()));
    let find = find.trim();
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for c in TemplateCategory::ALL {
            if !find.is_empty() {
                break;
            }
            let sel = cat == c;
            let font = egui::FontId::proportional(12.0);
            let ink = if sel { Color32::WHITE } else { text_primary() };
            let g = ui
                .painter()
                .layout_no_wrap(crate::i18n::say(c.label()).to_owned(), font, ink);
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(g.size().x + 20.0, 28.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(
                rect,
                14,
                if sel {
                    accent_color()
                } else {
                    crate::ui::theme::fill_control()
                },
            );
            p.galley(
                Pos2::new(rect.left() + 10.0, rect.center().y - g.size().y * 0.5),
                g,
                ink,
            );
            if resp.clicked() {
                cat = c;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(cat_id, cat));
    ui.add_space(8.0);

    let gap = 12.0;
    let avail = ui.available_width().min(960.0);
    let least = if avail > 560.0 { 104.0 } else { 88.0 };
    let cols = (((avail + gap) / (least + gap)).floor() as usize).clamp(2, 7);
    let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32)
        .floor()
        .max(64.0);
    let card_h = card_height(size, card_w, landscape).min(card_w * 1.5);
    let items: Vec<PaperTemplate> = PaperTemplate::ALL
        .iter()
        .copied()
        .filter(|t| {
            if find.is_empty() {
                return t.category() == cat;
            }
            [
                crate::i18n::say(t.label()),
                crate::i18n::say(t.details()),
                crate::i18n::say(t.category().label()),
            ]
            .iter()
            .any(|s| crate::ui::nsm::contains_ascii_ci(s, find))
        })
        .collect();
    if items.is_empty() {
        ui.label(
            egui::RichText::new(crate::i18n::say("No paper with that name"))
                .color(text_secondary()),
        );
    }
    ui.spacing_mut().item_spacing = Vec2::splat(gap);
    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for &t in row {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                    let selected = *template == t;
                    let lift = crate::ui::motion::tween(
                        ui.ctx(),
                        resp.id.with("lift"),
                        resp.hovered() as u8 as f32,
                        0.12,
                        crate::ui::motion::EASE,
                    );
                    let r = rect.translate(Vec2::new(0.0, -2.0 * lift));
                    ui.painter().rect_filled(
                        r.expand(1.0).translate(Vec2::new(0.0, 2.0)),
                        6,
                        Color32::from_black_alpha(20),
                    );
                    paint_template_art(ui.painter(), r, t, theme, size, landscape);
                    let ring = if selected {
                        EStroke::new(2.5_f32, crate::ui::theme::accent_color())
                    } else {
                        EStroke::new(1.0_f32, Color32::TRANSPARENT)
                    };
                    ui.painter().rect_stroke(
                        r,
                        4,
                        ring,
                        if selected {
                            StrokeKind::Outside
                        } else {
                            StrokeKind::Inside
                        },
                    );
                    if selected {
                        let badge = Rect::from_center_size(
                            Pos2::new(r.right() - 10.0, r.top() + 10.0),
                            Vec2::splat(16.0),
                        );
                        ui.painter().circle_filled(
                            badge.center(),
                            8.0,
                            crate::ui::theme::accent_color(),
                        );
                        crate::ui::icons::paint_icon(
                            ui.painter(),
                            badge.shrink(3.5),
                            crate::ui::icons::IconKind::Check,
                            crate::ui::theme::on_accent(),
                        );
                    }
                    ui.add_sized(
                        Vec2::new(card_w, 16.0),
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::say(t.label()))
                                .size(11.5)
                                .color(if selected {
                                    crate::ui::theme::accent_color()
                                } else {
                                    text_primary()
                                }),
                        )
                        .truncate(),
                    );
                    resp.clone().on_hover_ui(|ui| {
                        let big_w = 260.0;
                        let (big, _) = ui.allocate_exact_size(
                            Vec2::new(big_w, card_height(size, big_w, landscape).min(big_w * 1.5)),
                            Sense::hover(),
                        );
                        paint_template_art(ui.painter(), big, t, theme, size, landscape);
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(crate::i18n::say(t.label()))
                                .strong()
                                .color(text_primary()),
                        );
                        ui.label(
                            egui::RichText::new(crate::i18n::say(t.details()))
                                .size(11.5)
                                .color(text_secondary()),
                        );
                    });
                    if resp.clicked() && !selected {
                        *template = t;
                        changed = true;
                    }
                });
            }
        });
    }
    changed
}

// ---------------------------------------------------------------------------------------------
// Whole-page previews (sidebar thumbnails, scrub card, pickers)
// ---------------------------------------------------------------------------------------------

/// Below this scale (screen px per mm) strokes are drawn as width-true polylines instead of full
/// variable-width ribbons: indistinguishable at thumbnail size and far cheaper.
const RIBBON_MIN_PX_PER_MM: f32 = 1.5;

thread_local! {
    /// The page picture (PDF page or photo) to draw under the ink of the next preview, set by the caller.
    static PREVIEW_BG: std::cell::Cell<Option<egui::TextureId>> = const { std::cell::Cell::new(None) };
}

/// Give the next `paint_page_preview` a background picture (taken once).
pub fn set_preview_background(tex: Option<egui::TextureId>) {
    PREVIEW_BG.with(|c| c.set(tex));
}

/// Render `page` into `rect` with the same painters the canvas uses: its real template, true
/// stroke widths and colours, every shape kind, and real text (not blobs). Highlighter ink sits
/// under pen ink, as on the page. Cheap enough to run live for every visible thumbnail, so edits
/// show up as they are made.
pub fn paint_page_preview(painter: &Painter, rect: Rect, page: &Page) {
    use crate::model::ink::PenTool;
    let (w_mm, _) = page.effective_dimensions_mm();
    let ppm = rect.width() / w_mm.max(1.0);
    let bg = page.theme.bg_color().to_egui();
    painter.rect_filled(rect, 4, bg);
    let clip = painter.with_clip_rect(rect);
    crate::ui::canvas::paint_page_template(&clip, page, rect, ppm);
    // The page's own picture (a PDF page, a photo): previews show the content, not only the ink.
    if let Some(tex) = PREVIEW_BG.with(|c| c.take()) {
        if page.rotation_deg.is_multiple_of(360) {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            clip.add(
                egui::epaint::RectShape::filled(rect, CornerRadius::same(4), Color32::WHITE)
                    .with_texture(tex, uv),
            );
        } else {
            crate::engine::pdf_view::paint_turned(
                &clip,
                tex,
                rect,
                page.rotation_deg,
                Color32::WHITE,
            );
        }
    }

    if ppm < RIBBON_MIN_PX_PER_MM {
        let cached = cached_preview_strokes(page, ppm);
        let origin = rect.min.to_vec2();
        for img in &page.images {
            let r = Rect::from_min_size(
                rect.min + Vec2::new(img.x, img.y) * ppm,
                Vec2::new(img.width, img.height) * ppm,
            );
            clip.rect_filled(r, 2, Color32::from_rgba_unmultiplied(120, 130, 150, 60));
            if r.width() > 14.0 && r.height() > 14.0 {
                crate::ui::icons::paint_icon(
                    &clip,
                    Rect::from_center_size(r.center(), Vec2::splat(12.0)),
                    crate::ui::icons::IconKind::Image,
                    Color32::from_rgba_unmultiplied(90, 100, 120, 170),
                );
            }
        }
        for (pts, w, col) in &cached.hl_lines {
            let shifted: Vec<Pos2> = pts.iter().map(|p| *p + origin).collect();
            clip.add(egui::Shape::line(shifted, EStroke::new(*w, *col)));
        }
        for (p, r, col) in &cached.hl_dots {
            clip.circle_filled(*p + origin, *r, *col);
        }
        for sh in &page.shapes {
            crate::ui::canvas::paint_vector_shape(&clip, sh, rect.min, ppm, false);
        }
        for (pts, w, col) in &cached.pen_lines {
            let shifted: Vec<Pos2> = pts.iter().map(|p| *p + origin).collect();
            clip.add(egui::Shape::line(shifted, EStroke::new(*w, *col)));
        }
        for (p, r, col) in &cached.pen_dots {
            clip.circle_filled(*p + origin, *r, *col);
        }
        paint_items_overlays(
            &clip,
            rect.min,
            ppm,
            &Items {
                tape: &page.tape_strips,
                images: &page.images,
                strokes: &page.strokes,
                shapes: &page.shapes,
                text_boxes: &page.text_boxes,
                sticky_notes: &page.sticky_notes,
            },
        );
        return;
    }

    let _ = PenTool::Highlighter;
    paint_items(
        &clip,
        rect.min,
        ppm,
        &Items {
            tape: &page.tape_strips,
            images: &page.images,
            strokes: &page.strokes,
            shapes: &page.shapes,
            text_boxes: &page.text_boxes,
            sticky_notes: &page.sticky_notes,
        },
    );
}

struct CachedPreviewStrokes {
    hl_lines: Vec<(Vec<Pos2>, f32, Color32)>,
    hl_dots: Vec<(Pos2, f32, Color32)>,
    pen_lines: Vec<(Vec<Pos2>, f32, Color32)>,
    pen_dots: Vec<(Pos2, f32, Color32)>,
}

fn cached_preview_strokes(page: &Page, ppm: f32) -> std::sync::Arc<CachedPreviewStrokes> {
    use crate::model::ink::PenTool;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    type Key = (uuid::Uuid, u64, u32);
    thread_local! {
        static CACHE: RefCell<VecDeque<(Key, std::sync::Arc<CachedPreviewStrokes>)>> = const { RefCell::new(VecDeque::new()) };
    }
    let key: Key = (page.id, page.quick_sig(), ppm.to_bits());
    CACHE.with(|c| {
        let mut list = c.borrow_mut();
        if let Some(pos) = list.iter().position(|(k, _)| *k == key)
            && let Some(entry) = list.remove(pos)
        {
            let arc = entry.1.clone();
            list.push_back(entry);
            return arc;
        }
        let mut hl_lines = Vec::new();
        let mut hl_dots = Vec::new();
        let mut pen_lines = Vec::new();
        let mut pen_dots = Vec::new();
        for stroke in &page.strokes {
            let is_hl = stroke.tool == PenTool::Highlighter;
            let col = crate::engine::smoothing::ink_color(stroke.color).to_egui();
            if stroke.samples.len() < 2 {
                if let Some(s) = stroke.samples.first() {
                    let dot = (
                        Pos2::new(s.x * ppm, s.y * ppm),
                        (stroke.base_width_mm * 0.5 * ppm).max(0.6),
                        col,
                    );
                    if is_hl {
                        hl_dots.push(dot);
                    } else {
                        pen_dots.push(dot);
                    }
                }
                continue;
            }
            let mut pts: Vec<Pos2> = Vec::with_capacity(stroke.samples.len().min(256));
            for sm in stroke.samples.iter() {
                let p = Pos2::new(sm.x * ppm, sm.y * ppm);
                if pts.last().is_none_or(|l| (*l - p).length_sq() >= 1.0) {
                    pts.push(p);
                }
            }
            if let (Some(sm), Some(lp)) = (stroke.samples.last(), pts.last().copied()) {
                let l = Pos2::new(sm.x * ppm, sm.y * ppm);
                if l != lp {
                    pts.push(l);
                }
            }
            if pts.len() >= 2 {
                let line = (pts, (stroke.base_width_mm * ppm).max(0.7), col);
                if is_hl {
                    hl_lines.push(line);
                } else {
                    pen_lines.push(line);
                }
            }
        }
        let arc = std::sync::Arc::new(CachedPreviewStrokes {
            hl_lines,
            hl_dots,
            pen_lines,
            pen_dots,
        });
        if list.len() >= 128 {
            list.pop_front();
        }
        list.push_back((key, arc.clone()));
        arc
    })
}

fn paint_items_overlays(clip: &Painter, origin: Pos2, ppm: f32, items: &Items) {
    let text_at = |text: &str, pos: Pos2, size_px: f32, color: Color32, wrap_px: f32| {
        if size_px < 2.2 {
            let w = (text.chars().take(24).count() as f32 * size_px * 0.5).min(wrap_px);
            clip.rect_filled(
                Rect::from_min_size(
                    pos + Vec2::new(0.0, size_px * 0.3),
                    Vec2::new(w, (size_px * 0.5).max(1.0)),
                ),
                0.5,
                color.gamma_multiply(0.55),
            );
            return;
        }
        let galley = clip.layout(
            text.to_owned(),
            egui::FontId::proportional(size_px),
            color,
            wrap_px.max(8.0),
        );
        clip.galley(pos, galley, color);
    };
    const PT_MM: f32 = 25.4 / 72.0;
    for tb in items.text_boxes {
        let r = Rect::from_min_size(
            origin + Vec2::new(tb.x, tb.y) * ppm,
            Vec2::new(tb.width, tb.height) * ppm,
        );
        if let Some(bgc) = tb.background {
            clip.rect_filled(r, 1, bgc.to_egui());
        }
        text_at(
            &tb.text,
            r.min,
            tb.font_size_pt * PT_MM * ppm,
            crate::engine::smoothing::ink_color(tb.color).to_egui(),
            r.width(),
        );
    }
    for sn in items.sticky_notes {
        let r = Rect::from_min_size(
            origin + Vec2::new(sn.x, sn.y) * ppm,
            Vec2::new(sn.width, sn.height) * ppm,
        );
        clip.rect_filled(
            r.translate(Vec2::new(0.0, 1.0)),
            2,
            Color32::from_black_alpha(30),
        );
        clip.rect_filled(r, 2, sn.color.to_egui());
        text_at(
            &sn.text,
            r.min + Vec2::splat(2.0 * ppm),
            3.2 * PT_MM * 3.0 * ppm,
            crate::ui::theme::WARM_HIGHLIGHT_SHADE,
            r.width() - 4.0 * ppm,
        );
    }
    for strip in items.tape.iter().filter(|s| !s.revealed) {
        let points = strip
            .points
            .iter()
            .map(|&(x, y)| origin + Vec2::new(x, y) * ppm)
            .collect();
        clip.add(egui::Shape::line(
            points,
            EStroke::new(strip.width_mm * ppm, strip.color.to_egui()),
        ));
    }
}

/// Borrowed content of a page or an element.
pub struct Items<'a> {
    pub tape: &'a [crate::model::ink::TapeStrip],
    pub images: &'a [crate::model::ink::PageImage],
    pub strokes: &'a [Stroke],
    pub shapes: &'a [crate::model::ink::VectorShape],
    pub text_boxes: &'a [crate::model::ink::TextBox],
    pub sticky_notes: &'a [crate::model::ink::StickyNote],
}

/// Draw page content with its origin at `origin` and `ppm` screen px per mm. `clip` must already
/// carry the clip rectangle.
pub fn paint_items(clip: &Painter, origin: Pos2, ppm: f32, items: &Items) {
    use crate::model::ink::PenTool;
    // Images: a tinted frame with the image glyph (pixels are not decoded for thumbnails).
    for img in items.images {
        let r = Rect::from_min_size(
            origin + Vec2::new(img.x, img.y) * ppm,
            Vec2::new(img.width, img.height) * ppm,
        );
        clip.rect_filled(r, 2, Color32::from_rgba_unmultiplied(120, 130, 150, 60));
        if r.width() > 14.0 && r.height() > 14.0 {
            crate::ui::icons::paint_icon(
                clip,
                Rect::from_center_size(r.center(), Vec2::splat(12.0)),
                crate::ui::icons::IconKind::Image,
                Color32::from_rgba_unmultiplied(90, 100, 120, 170),
            );
        }
    }

    let draw_stroke = |stroke: &Stroke| {
        if stroke.samples.len() < 2 {
            if let Some(s) = stroke.samples.first() {
                clip.circle_filled(
                    origin + Vec2::new(s.x, s.y) * ppm,
                    (stroke.base_width_mm * 0.5 * ppm).max(0.6),
                    crate::engine::smoothing::ink_color(stroke.color).to_egui(),
                );
            }
            return;
        }
        if ppm >= RIBBON_MIN_PX_PER_MM {
            paint_stroke_uncached(clip, stroke, origin, ppm, false);
        } else {
            // Keep one point per ~1 px of travel, always keeping the last.
            let mut pts: Vec<Pos2> = Vec::with_capacity(stroke.samples.len().min(256));
            for sm in stroke.samples.iter() {
                let p = origin + Vec2::new(sm.x, sm.y) * ppm;
                if pts.last().is_none_or(|l| (*l - p).length() >= 1.0) {
                    pts.push(p);
                }
            }
            let last = stroke
                .samples
                .last()
                .map(|sm| origin + Vec2::new(sm.x, sm.y) * ppm);
            if let (Some(l), Some(lp)) = (last, pts.last().copied())
                && l != lp
            {
                pts.push(l);
            }
            if pts.len() >= 2 {
                let c = crate::engine::smoothing::ink_color(stroke.color).to_egui();
                clip.add(egui::Shape::line(
                    pts,
                    EStroke::new((stroke.base_width_mm * ppm).max(0.7), c),
                ));
            }
        }
    };
    for st in items
        .strokes
        .iter()
        .filter(|s| s.tool == PenTool::Highlighter)
    {
        draw_stroke(st);
    }
    for sh in items.shapes {
        crate::ui::canvas::paint_vector_shape(clip, sh, origin, ppm, false);
    }
    for st in items
        .strokes
        .iter()
        .filter(|s| s.tool != PenTool::Highlighter)
    {
        draw_stroke(st);
    }

    let text_at = |text: &str, pos: Pos2, size_px: f32, color: Color32, wrap_px: f32| {
        if size_px < 2.2 {
            // Too small to read: a line of "text colour" the width of the first row.
            let w = (text.chars().take(24).count() as f32 * size_px * 0.5).min(wrap_px);
            clip.rect_filled(
                Rect::from_min_size(
                    pos + Vec2::new(0.0, size_px * 0.3),
                    Vec2::new(w, (size_px * 0.5).max(1.0)),
                ),
                0.5,
                color.gamma_multiply(0.55),
            );
            return;
        }
        let galley = clip.layout(
            text.to_owned(),
            egui::FontId::proportional(size_px),
            color,
            wrap_px.max(8.0),
        );
        clip.galley(pos, galley, color);
    };
    const PT_MM: f32 = 25.4 / 72.0;
    for tb in items.text_boxes {
        let r = Rect::from_min_size(
            origin + Vec2::new(tb.x, tb.y) * ppm,
            Vec2::new(tb.width, tb.height) * ppm,
        );
        if let Some(bgc) = tb.background {
            clip.rect_filled(r, 1, bgc.to_egui());
        }
        text_at(
            &tb.text,
            r.min,
            tb.font_size_pt * PT_MM * ppm,
            crate::engine::smoothing::ink_color(tb.color).to_egui(),
            r.width(),
        );
    }
    for sn in items.sticky_notes {
        let r = Rect::from_min_size(
            origin + Vec2::new(sn.x, sn.y) * ppm,
            Vec2::new(sn.width, sn.height) * ppm,
        );
        clip.rect_filled(
            r.translate(Vec2::new(0.0, 1.0)),
            2,
            Color32::from_black_alpha(30),
        );
        clip.rect_filled(r, 2, sn.color.to_egui());
        text_at(
            &sn.text,
            r.min + Vec2::splat(2.0 * ppm),
            3.2 * PT_MM * 3.0 * ppm,
            crate::ui::theme::WARM_HIGHLIGHT_SHADE,
            r.width() - 4.0 * ppm,
        );
    }
    for strip in items.tape.iter().filter(|s| !s.revealed) {
        let points = strip
            .points
            .iter()
            .map(|&(x, y)| origin + Vec2::new(x, y) * ppm)
            .collect();
        clip.add(egui::Shape::line(
            points,
            EStroke::new(strip.width_mm * ppm, strip.color.to_egui()),
        ));
    }
}

/// Handwriting scaled to fit `rect`, on paper so that dark ink shows on a dark screen too.
pub fn paint_ink_fitted(painter: &Painter, rect: Rect, strokes: &[Stroke]) {
    let paper = PaperTheme::White.bg_color().to_egui();
    painter.rect_filled(rect, 10, paper);
    let mut all = strokes.iter().map(|s| s.aabb);
    let Some(first) = all.next() else { return };
    let b = all.fold(first, |a, b| a.union(&b));
    let (w, h) = (b.max_x - b.min_x, b.max_y - b.min_y);
    let inner = rect.shrink(12.0);
    // Never larger than twice the size it was written in.
    let ppm = (inner.width() / w.max(1.0))
        .min(inner.height() / h.max(1.0))
        .min(7.6);
    let origin = inner.center() - Vec2::new(b.min_x + w * 0.5, b.min_y + h * 0.5) * ppm;
    paint_items(
        &painter.with_clip_rect(rect),
        origin,
        ppm,
        &Items {
            tape: &[],
            images: &[],
            strokes,
            shapes: &[],
            text_boxes: &[],
            sticky_notes: &[],
        },
    );
}

/// Thumbnail of a saved element: its content scaled to fit `rect` (centred, 8% padding) on a
/// soft card.
pub fn paint_element_thumbnail(
    painter: &Painter,
    rect: Rect,
    el: &crate::model::library::ElementItem,
    theme: PaperTheme,
) {
    let bg = theme.bg_color().to_egui();
    painter.rect_filled(rect, 8, bg);
    painter.rect_stroke(
        rect,
        8,
        EStroke::new(1.0_f32, Color32::from_black_alpha(26)),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(rect.width().min(rect.height()) * 0.08);
    let ppm = (inner.width() / el.width_mm.max(1.0)).min(inner.height() / el.height_mm.max(1.0));
    let origin = inner.center() - Vec2::new(el.width_mm, el.height_mm) * ppm * 0.5;
    paint_items(
        &painter.with_clip_rect(rect),
        origin,
        ppm,
        &Items {
            tape: &el.tape,
            images: &el.images,
            strokes: &el.strokes,
            shapes: &el.shapes,
            text_boxes: &el.text_boxes,
            sticky_notes: &el.sticky_notes,
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------------------------

/// Control points of a canonical swatch for `kind`, in a 20 x 20 mm design box.
pub fn shape_swatch_points(kind: crate::model::ink::ShapeKind) -> Vec<(f32, f32)> {
    use crate::model::ink::ShapeKind::*;
    match kind {
        Line | Arrow | DoubleArrow => vec![(3.0, 17.0), (17.0, 3.0)],
        Connector | ConnectorBoth | ConnectorPlain => {
            vec![(2.5, 15.0), (10.0, 15.0), (10.0, 5.0), (17.5, 5.0)]
        }
        Spline => vec![(2.5, 14.0), (7.0, 5.0), (13.0, 15.0), (17.5, 6.0)],
        Pentagon => crate::model::shapes::regular_polygon_in_box((2.5, 2.5), (17.5, 17.5), 5),
        Hexagon => crate::model::shapes::regular_polygon_in_box((2.5, 2.5), (17.5, 17.5), 6),
        Diamond => crate::model::shapes::diamond_in_box((2.5, 3.5), (17.5, 16.5)),
        Parallelogram => crate::model::shapes::parallelogram_in_box((2.0, 5.0), (18.0, 15.0)),
        Terminator => crate::model::shapes::terminator_in_box((2.0, 5.5), (18.0, 14.5)),
        Arc => vec![(2.5, 15.0), (10.0, 4.0), (17.5, 15.0)],
        SpeechBubble => vec![(2.0, 3.0), (18.0, 13.0), (6.5, 17.5)],
        CalloutBox => vec![(6.0, 4.0), (18.0, 16.0), (2.0, 10.0)],
        Rectangle | CloudedRectangle => vec![(3.0, 5.0), (17.0, 15.0)],
        Polyline => vec![(2.5, 15.0), (8.0, 5.0), (13.0, 14.0), (17.5, 5.0)],
        Circle => vec![(3.0, 3.0), (17.0, 17.0)],
        Ellipse => vec![(2.0, 5.0), (18.0, 15.0)],
        Triangle => vec![(10.0, 3.0), (17.5, 16.0), (2.5, 16.0)],
        Polygon => (0..6)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 6.0 - std::f32::consts::FRAC_PI_2;
                (10.0 + 7.5 * a.cos(), 10.0 + 7.5 * a.sin())
            })
            .collect(),
    }
}

/// Paint `kind` with the canvas's own shape painter, so the swatch is the shape the tool draws.
pub fn paint_shape_swatch(
    painter: &Painter,
    rect: Rect,
    kind: crate::model::ink::ShapeKind,
    stroke: RgbaColor,
    fill: Option<RgbaColor>,
) {
    let shape =
        crate::model::ink::VectorShape::simple(kind, shape_swatch_points(kind), stroke, fill, 1.4);
    crate::ui::canvas::paint_vector_shape(painter, &shape, rect.min, rect.width() / 20.0, false);
}

/// Row of shape buttons, each showing the shape. Returns true when the selection changed.
/// The shape picker as one control: a button showing the current shape that opens a grid of all of them
/// (eighteen swatches in a row made the bar wider than the window). True when the choice changed.
pub fn shape_picker_popup(
    ui: &mut Ui,
    kind: &mut crate::model::ink::ShapeKind,
    filled: bool,
    kinds: &[crate::model::ink::ShapeKind],
) -> bool {
    use crate::ui::theme::{icon_fg, toolbar_hover};
    let id = ui.scope_id().with("shape_picker_open");
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(crate::ui::grid::CONTROL + 14.0, crate::ui::grid::CONTROL),
        Sense::click(),
    );
    if open || resp.hovered() {
        ui.painter().rect_filled(rect, 8, toolbar_hover());
    }
    let c = |c: Color32| RgbaColor {
        r: c.r(),
        g: c.g(),
        b: c.b(),
        a: 255,
    };
    let swatch = Rect::from_center_size(
        rect.center() - Vec2::new(5.0, 0.0),
        Vec2::splat(crate::ui::grid::CONTROL - 12.0),
    );
    paint_shape_swatch(
        ui.painter(),
        swatch,
        *kind,
        c(icon_fg()),
        if filled {
            Some(RgbaColor {
                a: 90,
                ..c(icon_fg())
            })
        } else {
            None
        },
    );
    let chev = Pos2::new(rect.right() - 8.0, rect.center().y);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            chev + Vec2::new(-3.5, -1.5),
            chev + Vec2::new(3.5, -1.5),
            chev + Vec2::new(0.0, 2.5),
        ],
        icon_fg(),
        egui::Stroke::NONE,
    ));
    let resp = resp.tip("Shape");
    let mut changed = false;
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    if open {
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + Vec2::new(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                crate::ui::surfaces::frame(
                    ui,
                    14,
                    crate::ui::surfaces::Elevation::Popover,
                    egui::Margin::same(8),
                    |ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(3.0);
                        for row in kinds.chunks(6) {
                            ui.horizontal(|ui| {
                                if shape_picker(ui, kind, filled, row) {
                                    changed = true;
                                }
                            });
                        }
                    },
                );
            });
        if changed || (area.response.clicked_elsewhere() && !resp.clicked()) {
            ui.data_mut(|d| d.insert_temp(id, false));
        }
    }
    changed
}

pub fn shape_picker(
    ui: &mut Ui,
    kind: &mut crate::model::ink::ShapeKind,
    filled: bool,
    kinds: &[crate::model::ink::ShapeKind],
) -> bool {
    use crate::ui::theme::{accent_color, icon_fg, toolbar_hover};
    let mut changed = false;
    for &k in kinds {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::splat(crate::ui::grid::CONTROL), Sense::click());
        let selected = *kind == k;
        let hov = crate::ui::motion::tween(
            ui.ctx(),
            resp.id.with("hov"),
            resp.hovered() as u8 as f32,
            0.12,
            crate::ui::motion::EASE,
        );
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, 8, accent_color());
        } else if hov > 0.01 {
            p.rect_filled(rect, 8, toolbar_hover().gamma_multiply(hov));
        }
        let ink = if selected {
            crate::ui::theme::on_accent()
        } else {
            icon_fg()
        };
        let c = |c: Color32| RgbaColor {
            r: c.r(),
            g: c.g(),
            b: c.b(),
            a: 255,
        };
        let fill = if filled {
            Some(RgbaColor { a: 90, ..c(ink) })
        } else {
            None
        };
        paint_shape_swatch(p, rect.shrink(6.0), k, c(ink), fill);
        if resp.tip(crate::i18n::say(k.label())).clicked() && !selected {
            *kind = k;
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pen(tool: PenTool) -> PenPreview {
        PenPreview {
            tool,
            color: RgbaColor::rgb(20, 20, 30),
            width_mm: 0.8,
            curve: PressureCurve::Linear,
            pressure_enabled: true,
            tilt_deg: 0.0,
            opacity: 1.0,
            pencil_grade: crate::engine::graphite::PencilGrade::Hb,
            brush: None,
        }
    }

    #[test]
    fn natural_pressure_rises_then_eases_off() {
        let p: Vec<f32> = (0..=20)
            .map(|i| PenPreview::raw_pressure(i as f32 / 20.0))
            .collect();
        let peak = p.iter().cloned().fold(0.0, f32::max);
        assert!(
            p[0] < 0.15 && peak > 0.9 && *p.last().unwrap() < 0.2,
            "{p:?}"
        );
    }

    #[test]
    fn soft_curve_draws_wider_than_firm_at_the_same_pressure() {
        let soft = PenPreview {
            curve: PressureCurve::Soft,
            ..pen(PenTool::BrushPen)
        };
        let firm = PenPreview {
            curve: PressureCurve::Firm,
            ..pen(PenTool::BrushPen)
        };
        assert!(soft.half_width_at(0.3) > firm.half_width_at(0.3));
    }

    #[test]
    fn disabling_pressure_flattens_a_brush_line() {
        let flat_ball = PenPreview {
            pressure_enabled: false,
            ..pen(PenTool::BallpointPen)
        };
        assert!((flat_ball.half_width_at(0.3) - flat_ball.half_width_at(0.6)).abs() < 1e-4);
        let flat = PenPreview {
            pressure_enabled: false,
            ..pen(PenTool::BrushPen)
        };
        let varying = pen(PenTool::BrushPen);
        // Without pressure, BrushPen only varies slightly from curve velocity, staying much flatter than varying pressure.
        let flat_range = (flat.half_width_at(0.45) - flat.half_width_at(0.04)).abs();
        let varying_range = (varying.half_width_at(0.45) - varying.half_width_at(0.04)).abs();
        assert!(
            flat_range < varying_range * 0.5,
            "flat_range={flat_range} vs varying_range={varying_range}"
        );
        assert!(varying.half_width_at(0.45) > varying.half_width_at(0.04));
    }

    #[test]
    fn tilt_broadens_pencil_and_brush_but_not_ballpoint() {
        for (tool, grows) in [
            (PenTool::Pencil, true),
            (PenTool::BrushPen, true),
            (PenTool::BallpointPen, false),
            (PenTool::Fineliner, false),
        ] {
            let upright = pen(tool).half_width_at(0.4);
            let tilted = PenPreview {
                tilt_deg: 60.0,
                ..pen(tool)
            }
            .half_width_at(0.4);
            assert_eq!(
                tilted > upright * 1.2,
                grows,
                "{tool:?}: {upright} vs {tilted}"
            );
        }
    }

    #[test]
    fn every_template_renders_distinct_geometry_on_every_theme() {
        // Render each template and compare shape counts: the picker must never show two
        // different templates identically (the old mini preview drew every one as ruled lines).
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(120.0, 170.0));
        let mut seen: Vec<(PaperTemplate, usize, Rect)> = Vec::new();
        for t in PaperTemplate::ALL {
            let mut out = ctx.run_pass(Default::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                paint_template_art(&painter, rect, t, PaperTheme::White, PaperSize::A4, false);
            });
            out.textures_delta.clear();
            let mut bounds = Rect::NOTHING;
            for c in &out.shapes {
                bounds = bounds.union(c.shape.visual_bounding_rect());
            }
            assert!(
                rect.expand(2.0).contains_rect(bounds),
                "{t:?} escapes its card: {bounds:?}"
            );
            seen.push((t, out.shapes.len(), bounds));
        }
        for (i, (a, na, _)) in seen.iter().enumerate() {
            for (b, nb, _) in &seen[i + 1..] {
                assert!(
                    na != nb || a.label() != b.label(),
                    "{a:?} and {b:?} look identical"
                );
            }
        }
        // Blank is the only template that draws just the paper.
        let paper = seen[0].1;
        assert!(paper <= 2);
        assert!(seen[1..].iter().all(|(_, n, _)| *n > paper));
    }

    #[test]
    fn page_preview_draws_real_content() {
        use crate::model::ink::{StickyNote, TextBox};
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(300.0, 424.0));
        let count = |page: &Page| {
            let mut out = ctx.run_pass(Default::default(), |ctx| {
                paint_page_preview(&ctx.layer_painter(egui::LayerId::background()), rect, page);
            });
            out.textures_delta.clear();
            out.shapes.len()
        };
        let blank = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
        let base = count(&blank);
        let mut inked = blank.clone();
        let samples: Vec<StrokeSample> = (0..30)
            .map(|i| StrokeSample {
                x: 20.0 + i as f32,
                y: 50.0 + (i as f32 * 0.4).sin() * 5.0,
                pressure: 0.6,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i * 10,
                twist: 0.0,
            })
            .collect();
        inked.strokes.push(Stroke::new(
            PenTool::FountainPen,
            RgbaColor::rgb(0, 0, 0),
            0.7,
            samples,
        ));
        assert!(count(&inked) > base, "a stroke adds shapes");
        let mut texted = blank.clone();
        texted.text_boxes.push(TextBox {
            id: uuid::Uuid::new_v4(),
            x: 20.0,
            y: 20.0,
            width: 90.0,
            height: 20.0,
            text: "Hello preview".into(),
            font_size_pt: 14.0,
            color: RgbaColor::rgb(0, 0, 0),
            ..Default::default()
        });
        assert!(count(&texted) > base, "real text is drawn, not a blob");
        let mut sticky = blank.clone();
        sticky.sticky_notes.push(StickyNote {
            id: uuid::Uuid::new_v4(),
            x: 30.0,
            y: 100.0,
            width: 50.0,
            height: 40.0,
            color: RgbaColor::rgb(255, 238, 130),
            text: "note".into(),
            ..Default::default()
        });
        assert!(count(&sticky) > base);
    }

    #[test]
    fn every_shape_swatch_fits_its_box_and_differs() {
        use crate::model::ink::ShapeKind;
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(20.0));
        let kinds = [
            ShapeKind::Line,
            ShapeKind::Arrow,
            ShapeKind::DoubleArrow,
            ShapeKind::Rectangle,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Triangle,
            ShapeKind::Pentagon,
            ShapeKind::Hexagon,
            ShapeKind::Arc,
            ShapeKind::SpeechBubble,
        ];
        let mut sizes = Vec::new();
        for k in kinds {
            let mut out = ctx.run_pass(Default::default(), |ctx| {
                paint_shape_swatch(
                    &ctx.layer_painter(egui::LayerId::background()),
                    rect,
                    k,
                    RgbaColor::rgb(0, 0, 0),
                    None,
                );
            });
            out.textures_delta.clear();
            let mut b = Rect::NOTHING;
            for c in &out.shapes {
                b = b.union(c.shape.visual_bounding_rect());
            }
            assert!(b.is_positive(), "{k:?} drew nothing");
            assert!(rect.expand(2.0).contains_rect(b), "{k:?} spills: {b:?}");
            sizes.push((k, (b.width() * 10.0) as i32, (b.height() * 10.0) as i32));
        }
        // Rectangle, circle and ellipse have different aspect ratios.
        let by = |k: ShapeKind| sizes.iter().find(|s| s.0 == k).unwrap();
        assert!(by(ShapeKind::Ellipse).1 > by(ShapeKind::Ellipse).2);
        assert!(by(ShapeKind::Rectangle).1 > by(ShapeKind::Rectangle).2);
        assert!((by(ShapeKind::Circle).1 - by(ShapeKind::Circle).2).abs() < 40);
        assert_eq!(shape_swatch_points(ShapeKind::Polygon).len(), 6);
        assert_eq!(shape_swatch_points(ShapeKind::Pentagon).len(), 5);
    }

    #[test]
    fn element_thumbnail_fits_its_card() {
        use crate::model::ink::{ShapeKind, VectorShape};
        let el = crate::model::library::ElementItem {
            id: uuid::Uuid::new_v4(),
            name: "Box".into(),
            collection: "Test".into(),
            width_mm: 40.0,
            height_mm: 20.0,
            shapes: vec![VectorShape::simple(
                ShapeKind::Rectangle,
                vec![(0.0, 0.0), (40.0, 20.0)],
                RgbaColor::rgb(0, 0, 0),
                None,
                1.0,
            )],
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::new(5.0, 5.0), Vec2::splat(64.0));
        let ctx = egui::Context::default();
        let mut out = ctx.run_pass(Default::default(), |ctx| {
            paint_element_thumbnail(
                &ctx.layer_painter(egui::LayerId::background()),
                rect,
                &el,
                PaperTheme::White,
            );
        });
        out.textures_delta.clear();
        let mut b = Rect::NOTHING;
        for c in &out.shapes {
            b = b.union(c.shape.visual_bounding_rect());
        }
        assert!(rect.expand(2.0).contains_rect(b), "{b:?}");
        assert!(out.shapes.len() >= 3, "card, border and the shape");
    }

    #[test]
    fn card_height_follows_paper_aspect() {
        assert!(
            card_height(PaperSize::A4, 100.0, true) < 100.0,
            "landscape cards are wider than tall"
        );
        assert_eq!(card_height(PaperSize::A4, 100.0, false), 141.0);
        assert!(
            card_height(PaperSize::UsLetter, 100.0, false)
                < card_height(PaperSize::A4, 100.0, false)
        );
    }

    #[test]
    fn the_fineliner_draws_one_constant_width_whatever_the_pen_does() {
        let steady = pen(PenTool::Fineliner).half_width_at(0.45);
        for p in [0.1_f32, 0.5, 1.0] {
            for tilt in [0.0_f32, 60.0] {
                let mut pv = PenPreview {
                    tilt_deg: tilt,
                    ..pen(PenTool::Fineliner)
                };
                pv.curve = PressureCurve::Soft;
                let w = pv.half_width_at(p.clamp(0.05, 0.95));
                assert!(
                    (w - steady).abs() < 1e-6,
                    "pressure {p} tilt {tilt}: {w} vs {steady}"
                );
            }
        }
        // Even the first and last samples are full width: no taper.
        assert!((pen(PenTool::Fineliner).half_width_at(0.0) - steady).abs() < 1e-6);
        assert!((pen(PenTool::Fineliner).half_width_at(1.0) - steady).abs() < 1e-6);
    }

    #[test]
    fn width_and_opacity_flow_into_the_stroke() {
        let thick = PenPreview {
            width_mm: 2.4,
            ..pen(PenTool::FountainPen)
        }
        .stroke();
        assert_eq!(thick.base_width_mm, 2.4);
        let faint = PenPreview {
            opacity: 0.4,
            ..pen(PenTool::FountainPen)
        }
        .stroke();
        assert_eq!(faint.color.a, 102);
        let hl = PenPreview {
            opacity: 0.5,
            color: RgbaColor::rgb(255, 204, 0),
            ..pen(PenTool::Highlighter)
        }
        .stroke();
        assert_eq!(hl.color.a, 128);
    }
}
