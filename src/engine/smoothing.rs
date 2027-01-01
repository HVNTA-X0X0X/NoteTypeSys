use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Painter, Pos2, Stroke as EguiStroke, Vec2};

use crate::model::ink::{PenTool, Stroke, StrokeSample, twist_key};

pub use super::smoothing_core::*;

/// One tessellated primitive in page-origin-relative pixel space.
#[derive(Clone)]
pub(crate) enum Part {
    Mesh(Mesh),
    Line {
        pts: Vec<Pos2>,
        width: f32,
        color: Color32,
    },
    Circle {
        center: Pos2,
        r: f32,
        color: Color32,
    },
    /// A pre-rendered pencil tile (graphite stamps + paper grain) and its page-relative rect.
    Raster {
        tex: egui::TextureHandle,
        rect: egui::Rect,
    },
    /// Raw pencil raster before converting directly into inkcache pixels.
    RawRaster {
        raster: crate::engine::graphite::PencilRaster,
        rect: egui::Rect,
    },
    /// Hardware `wgpu` GPU capsule-SDF ink stroke (Highlighter, Graphite/Coloured Pencil, Crayon, Watercolour).
    GpuInk {
        pts_local: Vec<[f32; 2]>,
        bounds_local: egui::Rect,
        radius_px: f32,
        color: Color32,
        brush: notesys_renderer::gpu_ink::GpuInkBrush,
        seed: f32,
    },
}

struct CacheEntry {
    key: (u32, u32, u32, u32, u32, u32, u32, bool),
    parts: Vec<Part>,
    last_used: u64,
}

thread_local! {
    static DARK_INK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Set by the page renderer: true while painting ink onto a dark page (colours are adapted).
pub fn set_dark_ink(on: bool) {
    DARK_INK.with(|d| d.set(on));
}

/// Whether dark-paper ink adaptation is currently active on this thread.
pub fn is_dark_ink() -> bool {
    DARK_INK.with(|d| d.get())
}

/// Ink colour as it should appear on the current page (HSL-adapted on dark paper).
pub fn ink_color(c: crate::model::ink::RgbaColor) -> crate::model::ink::RgbaColor {
    if DARK_INK.with(|d| d.get()) {
        c.adapt_for_dark()
    } else {
        c
    }
}

thread_local! {
    static STROKE_CACHE: std::cell::RefCell<(u64, rustc_hash::FxHashMap<uuid::Uuid, CacheEntry>)> =
        std::cell::RefCell::new((0, rustc_hash::FxHashMap::default()));
    static LIVE_HL_TEX: std::cell::RefCell<Option<egui::TextureHandle>> = const { std::cell::RefCell::new(None) };
}

/// Call once per frame: advances the frame counter and evicts strokes not drawn recently.
pub fn stroke_cache_begin_frame() {
    STROKE_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.0 += 1;
        let frame = c.0;
        let budget = crate::perf::HardwareBudget::current();
        if c.1.len() > budget.stroke_mesh_cache_cap || frame.is_multiple_of(90) {
            c.1.retain(|_, e| frame.saturating_sub(e.last_used) < budget.stroke_mesh_cache_ttl);
            if c.1.capacity() > budget.stroke_mesh_cache_cap.saturating_mul(2).max(256) {
                c.1.shrink_to_fit();
            }
        }
    });
}

/// Immediately release cached tessellated stroke meshes (e.g. when returning to Library or minimizing).
pub fn stroke_cache_clear() {
    STROKE_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if !c.1.is_empty() {
            c.1.clear();
            c.1.shrink_to_fit();
        }
    });
    LIVE_HL_TEX.with(|t| {
        *t.borrow_mut() = None;
    });
}

fn stroke_key(
    stroke: &Stroke,
    px_per_mm: f32,
    selected: bool,
) -> (u32, u32, u32, u32, u32, u32, u32, bool) {
    let extra = (stroke.tool as u32)
        ^ ((stroke.pencil_grade as u32) << 8)
        ^ (u32::from(midpoint_bezier_mode()) << 16)
        ^ ((stroke.dash as u32) << 20)
        ^ (u32::from(stroke.fill) << 24)
        ^ if stroke.tool == PenTool::Calligraphy {
            calligraphy_angle_deg().to_bits().rotate_left(3) ^ twist_key(&stroke.samples)
        } else {
            0
        };
    (
        px_per_mm.to_bits(),
        stroke.samples.len() as u32,
        stroke.aabb.min_x.to_bits() ^ stroke.base_width_mm.to_bits().rotate_left(7),
        stroke.aabb.min_y.to_bits(),
        stroke.aabb.max_x.to_bits(),
        stroke.aabb.max_y.to_bits() ^ extra,
        {
            let c = ink_color(stroke.color);
            u32::from_le_bytes([c.r, c.g, c.b, c.a])
        },
        selected,
    )
}

fn emit_parts(painter: &Painter, parts: &[Part], origin: Pos2) {
    emit_parts_scaled(painter, parts, origin, 1.0);
}

/// Emit cached tessellated parts translated by `origin` and scaled in-place by `scale_ratio`.
pub(crate) fn emit_parts_scaled(painter: &Painter, parts: &[Part], origin: Pos2, scale_ratio: f32) {
    let off = origin.to_vec2();
    let unit = (scale_ratio - 1.0).abs() < 1e-3;
    for p in parts {
        match p {
            Part::Mesh(m) => {
                let mut out = Mesh {
                    indices: m.indices.clone(),
                    vertices: Vec::with_capacity(m.vertices.len()),
                    texture_id: m.texture_id,
                };
                for v in &m.vertices {
                    let mut tv = *v;
                    tv.pos = if unit {
                        tv.pos + off
                    } else {
                        Pos2::new(tv.pos.x * scale_ratio, tv.pos.y * scale_ratio) + off
                    };
                    out.vertices.push(tv);
                }
                painter.add(egui::Shape::mesh(out));
            }
            Part::Line { pts, width, color } => {
                let mut out_pts = Vec::with_capacity(pts.len());
                for &q in pts {
                    out_pts.push(if unit {
                        q + off
                    } else {
                        Pos2::new(q.x * scale_ratio, q.y * scale_ratio) + off
                    });
                }
                painter.add(egui::Shape::line(
                    out_pts,
                    EguiStroke::new(*width * scale_ratio, *color),
                ));
            }
            Part::Circle { center, r, color } => {
                let c = if unit {
                    *center + off
                } else {
                    Pos2::new(center.x * scale_ratio, center.y * scale_ratio) + off
                };
                painter.circle_filled(c, *r * scale_ratio, *color);
            }
            Part::RawRaster { .. } => {}
            Part::Raster { tex, rect } => {
                let target = if unit {
                    rect.translate(off)
                } else {
                    egui::Rect::from_min_max(
                        Pos2::new(rect.min.x * scale_ratio, rect.min.y * scale_ratio) + off,
                        Pos2::new(rect.max.x * scale_ratio, rect.max.y * scale_ratio) + off,
                    )
                };
                painter.image(
                    tex.id(),
                    target,
                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            Part::GpuInk {
                pts_local,
                bounds_local,
                radius_px,
                color,
                brush,
                seed,
            } => {
                if let Some(fmt) = crate::engine::gpu_ink::target_format() {
                    let target = if unit {
                        bounds_local.translate(off)
                    } else {
                        egui::Rect::from_min_max(
                            Pos2::new(
                                bounds_local.min.x * scale_ratio,
                                bounds_local.min.y * scale_ratio,
                            ) + off,
                            Pos2::new(
                                bounds_local.max.x * scale_ratio,
                                bounds_local.max.y * scale_ratio,
                            ) + off,
                        )
                    };
                    thread_local! {
                        static GPU_PTS_SCRATCH: std::cell::RefCell<Vec<[f32; 2]>> = const { std::cell::RefCell::new(Vec::new()) };
                    }
                    let capsules = GPU_PTS_SCRATCH.with(|cell| {
                        let mut buf = cell.borrow_mut();
                        buf.clear();
                        buf.reserve(pts_local.len());
                        if unit {
                            for &[x, y] in pts_local {
                                buf.push([x + off.x, y + off.y]);
                            }
                        } else {
                            for &[x, y] in pts_local {
                                buf.push([x * scale_ratio + off.x, y * scale_ratio + off.y]);
                            }
                        }
                        notesys_renderer::gpu_ink::polyline_to_gpu_capsules(&buf)
                    });
                    if !capsules.is_empty() && target.is_positive() {
                        painter.add(crate::engine::gpu_ink::make_gpu_ink_callback(
                            target,
                            capsules,
                            *color,
                            (*radius_px * scale_ratio).max(1.0),
                            *brush,
                            *seed,
                            fmt,
                            painter.ctx().cumulative_pass_nr(),
                        ));
                    }
                }
            }
        }
    }
}

/// A pencil (or imported brush) stroke rendered by the graphite engine, and where it goes in
/// page-relative pixels.
pub(crate) fn pencil_raster(
    stroke: &Stroke,
    resampled: &[StrokeSample],
    color: Color32,
    px_per_mm: f32,
) -> Option<(crate::engine::graphite::PencilRaster, egui::Rect)> {
    use crate::engine::graphite::{Sample, rasterise};
    let mut samples = Vec::with_capacity(resampled.len());
    for s in resampled {
        samples.push(Sample {
            x: s.x,
            y: s.y,
            pressure: s.pressure,
            tilt_x: s.tilt_x,
            tilt_y: s.tilt_y,
            t_ms: s.timestamp_ms,
        });
    }
    // Seeded from the first sample, not the stroke id, so the live preview and the committed
    // stroke jitter identically (no visible pop when the pen lifts).
    let first = stroke.samples.first()?;
    let seed = (first.x.to_bits() as u64) << 32
        ^ first.y.to_bits() as u64
        ^ first.timestamp_ms.rotate_left(17);
    let imported = stroke.brush.and_then(crate::model::brushes::get);
    let brush: &crate::engine::graphite::StampBrush = imported
        .as_deref()
        .unwrap_or_else(|| stroke.pencil_grade.brush());
    let r = rasterise(
        &samples,
        stroke.base_width_mm,
        [color.r(), color.g(), color.b()],
        color.a(),
        brush,
        px_per_mm,
        seed,
    )?;
    let min = Pos2::new(r.origin_px.0, r.origin_px.1);
    let rect = egui::Rect::from_min_size(
        min,
        Vec2::new(r.width as f32 * r.downscale, r.height as f32 * r.downscale),
    );
    Some((r, rect))
}

/// Render a pencil stroke with the graphite engine and upload it as a texture.
fn pencil_parts(
    ctx: &egui::Context,
    stroke: &Stroke,
    resampled: &[StrokeSample],
    color: Color32,
    px_per_mm: f32,
    selected_highlight: bool,
) -> Vec<Part> {
    if stroke.brush.is_none()
        && crate::engine::gpu_ink::target_format().is_some()
        && !resampled.is_empty()
    {
        let width_scale = match stroke.pencil_grade {
            crate::engine::graphite::PencilGrade::Watercolour => 1.55,
            crate::engine::graphite::PencilGrade::Crayon => 1.25,
            crate::engine::graphite::PencilGrade::SixB => 1.10,
            _ => 1.0,
        };
        let radius_px = (stroke.base_width_mm * px_per_mm * 0.5 * width_scale).max(1.0);
        let pad = radius_px + 4.0;
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut pts_local = Vec::with_capacity(resampled.len());
        for s in resampled {
            let x = s.x * px_per_mm;
            let y = s.y * px_per_mm;
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                pts_local.push([x, y]);
            }
        }
        if !pts_local.is_empty() && min_x.is_finite() {
            let bounds_local = egui::Rect::from_min_max(
                Pos2::new(min_x - pad, min_y - pad),
                Pos2::new(max_x + pad, max_y + pad),
            );
            let first = stroke.samples.first().copied().unwrap_or(resampled[0]);
            let seed = ((first.x.to_bits() ^ first.y.to_bits()) & 0xFFFF) as f32 * 0.01;
            let mut out = Vec::with_capacity(if selected_highlight { 2 } else { 1 });
            if selected_highlight {
                let pts: Vec<Pos2> = pts_local.iter().map(|&[x, y]| Pos2::new(x, y)).collect();
                out.push(Part::Line {
                    pts,
                    width: stroke.base_width_mm * px_per_mm * 1.65 + 5.0,
                    color: crate::ui::theme::accent_color().gamma_multiply(0.35),
                });
            }
            out.push(Part::GpuInk {
                pts_local,
                bounds_local,
                radius_px,
                color,
                brush: crate::engine::gpu_ink::gpu_brush_for_pencil(stroke.pencil_grade),
                seed,
            });
            return out;
        }
    }
    let Some((r, rect)) = pencil_raster(stroke, resampled, color, px_per_mm) else {
        return Vec::new();
    };
    let Some(img) = crate::engine::pdf_view::safe_color_image_rgba([r.width, r.height], &r.rgba)
    else {
        return Vec::new();
    };
    let Some(tex) = crate::engine::pdf_view::safe_load_texture(
        ctx,
        format!("pencil-{}", stroke.id),
        img,
        egui::TextureOptions::LINEAR,
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if selected_highlight {
        let pts: Vec<Pos2> = resampled
            .iter()
            .map(|s| Pos2::new(s.x * px_per_mm, s.y * px_per_mm))
            .collect();
        out.push(Part::Line {
            pts,
            width: stroke.base_width_mm * px_per_mm * 1.65 + 5.0,
            color: crate::ui::theme::accent_color().gamma_multiply(0.35),
        });
    }
    out.push(Part::Raster { tex, rect });
    out
}

/// Zero-streak freehand highlighter rasterizer using single-pass MAX-coverage capsule SDF.
///
/// Because each pixel takes `cov = cov.max(seg_cov)` instead of additive alpha blending, a single
/// freehand highlighter stroke NEVER self-overlaps, streaks, or darkens on curves, corners,
/// zigzags, loops, or backtracking — while separate strokes still layer naturally on pen-up.
pub(crate) fn highlighter_raster(
    resampled: &[StrokeSample],
    base_width_mm: f32,
    color: Color32,
    px_per_mm: f32,
) -> Option<(crate::engine::graphite::PencilRaster, egui::Rect)> {
    if resampled.is_empty() || !px_per_mm.is_finite() || px_per_mm <= 0.0 {
        return None;
    }
    let half_w = (base_width_mm * px_per_mm * 0.5).max(1.0);
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut pts: smallvec::SmallVec<[Pos2; 128]> =
        smallvec::SmallVec::with_capacity(resampled.len());
    for s in resampled {
        if !s.x.is_finite() || !s.y.is_finite() {
            continue;
        }
        let p = Pos2::new(s.x * px_per_mm, s.y * px_per_mm);
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
        pts.push(p);
    }
    if pts.is_empty() || !min_x.is_finite() {
        return None;
    }

    let pad = half_w + 2.5;
    let ox = (min_x - pad).floor();
    let oy = (min_y - pad).floor();
    let raw_w = ((max_x + pad).ceil() - ox).max(2.0);
    let raw_h = ((max_y + pad).ceil() - oy).max(2.0);
    let max_side = crate::engine::graphite::MAX_SIDE;
    let downscale = (raw_w.max(raw_h) / max_side).max(1.0);
    let inv_ds = 1.0 / downscale;
    let w = (raw_w * inv_ds).ceil().clamp(2.0, max_side) as usize;
    let h = (raw_h * inv_ds).ceil().clamp(2.0, max_side) as usize;
    if w.saturating_mul(h) > 12_000_000 {
        return None;
    }

    let r = (half_w * inv_ds).max(0.85);
    let r_outer = r + 0.75;
    let r_outer_sq = r_outer * r_outer;
    let r_inner = (r - 0.75).max(0.0);
    let r_inner_sq = r_inner * r_inner;
    let mut cov = vec![0.0_f32; w * h];

    let stamp_capsule = |cov: &mut [f32], a: Pos2, b: Pos2| {
        let ax = (a.x - ox) * inv_ds;
        let ay = (a.y - oy) * inv_ds;
        let bx = (b.x - ox) * inv_ds;
        let by = (b.y - oy) * inv_ds;
        let max_x = (w as isize - 1).max(0);
        let max_y = (h as isize - 1).max(0);
        let x0 = ((ax.min(bx) - r_outer).floor() as isize).clamp(0, max_x) as usize;
        let x1 = ((ax.max(bx) + r_outer).ceil() as isize).clamp(0, max_x) as usize;
        let y0 = ((ay.min(by) - r_outer).floor() as isize).clamp(0, max_y) as usize;
        let y1 = ((ay.max(by) + r_outer).ceil() as isize).clamp(0, max_y) as usize;
        let abx = bx - ax;
        let aby = by - ay;
        let ab_len_sq = abx * abx + aby * aby;
        let inv_ab = if ab_len_sq > 1e-6 {
            1.0 / ab_len_sq
        } else {
            0.0
        };

        for y in y0..=y1 {
            let py = y as f32 + 0.5;
            let row = &mut cov[y * w..y * w + w];
            let p_ay = py - ay;
            for (x, cell) in row.iter_mut().enumerate().take(x1 + 1).skip(x0) {
                if *cell >= 1.0 {
                    continue;
                }
                let px = x as f32 + 0.5;
                let p_ax = px - ax;
                let (dx, dy) = if inv_ab > 0.0 {
                    let t = ((p_ax * abx + p_ay * aby) * inv_ab).clamp(0.0, 1.0);
                    (p_ax - abx * t, p_ay - aby * t)
                } else {
                    (p_ax, p_ay)
                };
                let d2 = dx * dx + dy * dy;
                if d2 >= r_outer_sq {
                    continue;
                }
                if d2 <= r_inner_sq {
                    *cell = 1.0;
                } else {
                    let c = (0.5 + (r - d2.sqrt())).clamp(0.0, 1.0);
                    if c > *cell {
                        *cell = c;
                    }
                }
            }
        }
    };

    if pts.len() == 1 {
        stamp_capsule(&mut cov, pts[0], pts[0]);
    } else {
        for seg in pts.windows(2) {
            stamp_capsule(&mut cov, seg[0], seg[1]);
        }
    }

    let [cr, cg, cb, ca] = color.to_srgba_unmultiplied();
    let base_a = ca as f32;
    let mut rgba = vec![0u8; w * h * 4];
    for (i, &c) in cov.iter().enumerate() {
        if c > 1e-3 {
            let a = (c * base_a).round().clamp(0.0, base_a) as u8;
            if a > 0 {
                let o = i * 4;
                rgba[o] = cr;
                rgba[o + 1] = cg;
                rgba[o + 2] = cb;
                rgba[o + 3] = a;
            }
        }
    }

    let rect = egui::Rect::from_min_size(
        Pos2::new(ox, oy),
        Vec2::new(w as f32 * downscale, h as f32 * downscale),
    );
    let raster = crate::engine::graphite::PencilRaster {
        origin_px: (ox, oy),
        width: w,
        height: h,
        downscale,
        rgba,
    };
    Some((raster, rect))
}

fn highlighter_parts(
    ctx: &egui::Context,
    stroke: &Stroke,
    resampled: &[StrokeSample],
    color: Color32,
    px_per_mm: f32,
    selected_highlight: bool,
) -> Vec<Part> {
    let Some((r, rect)) = highlighter_raster(resampled, stroke.base_width_mm, color, px_per_mm)
    else {
        return Vec::new();
    };
    let Some(img) = crate::engine::pdf_view::safe_color_image_rgba([r.width, r.height], &r.rgba)
    else {
        return Vec::new();
    };
    let Some(tex) = crate::engine::pdf_view::safe_load_texture(
        ctx,
        format!("hl-{}", stroke.id),
        img,
        egui::TextureOptions::LINEAR,
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if selected_highlight {
        let pts: Vec<Pos2> = resampled
            .iter()
            .map(|s| Pos2::new(s.x * px_per_mm, s.y * px_per_mm))
            .collect();
        out.push(Part::Line {
            pts,
            width: stroke.base_width_mm * px_per_mm + 4.0,
            color: crate::ui::theme::accent_color().gamma_multiply(0.43),
        });
    }
    out.push(Part::Raster { tex, rect });
    out
}

/// Crisp, zero-overlap feathered flat-chisel quad mesh for 2-point straight-line highlighters.
fn tessellate_straight_highlighter(
    p0: Pos2,
    p1: Pos2,
    half_w: f32,
    color: Color32,
    selected_highlight: bool,
) -> Vec<Part> {
    let mut out = Vec::new();
    let d = p1 - p0;
    let len = d.length();
    let dir = if len > 1e-4 { d / len } else { Vec2::X };
    let nrm = Vec2::new(-dir.y, dir.x);
    let q0 = p0 - dir * (half_w * 0.12);
    let q1 = p1 + dir * (half_w * 0.12);

    if selected_highlight {
        let hc = crate::ui::theme::accent_color().gamma_multiply(0.43);
        let hr = half_w + 2.5;
        let mut hm = Mesh::default();
        hm.vertices.extend_from_slice(&[
            Vertex {
                pos: q0 + nrm * hr,
                uv: Pos2::ZERO,
                color: hc,
            },
            Vertex {
                pos: q0 - nrm * hr,
                uv: Pos2::ZERO,
                color: hc,
            },
            Vertex {
                pos: q1 + nrm * hr,
                uv: Pos2::ZERO,
                color: hc,
            },
            Vertex {
                pos: q1 - nrm * hr,
                uv: Pos2::ZERO,
                color: hc,
            },
        ]);
        hm.indices.extend_from_slice(&[0, 1, 2, 1, 3, 2]);
        out.push(Part::Mesh(hm));
    }

    let core = (half_w - 0.55).max(0.25);
    let outer = half_w + 0.55;
    let fringe = Color32::TRANSPARENT;
    let mut m = Mesh::default();
    for &pt in &[q0, q1] {
        for (off, col) in [
            (outer, fringe),
            (core, color),
            (-core, color),
            (-outer, fringe),
        ] {
            m.vertices.push(Vertex {
                pos: pt + nrm * off,
                uv: Pos2::ZERO,
                color: col,
            });
        }
    }
    for k in 0..3u32 {
        let (p_a, p_b, c_a, c_b) = (k, k + 1, 4 + k, 4 + k + 1);
        m.indices.extend_from_slice(&[p_a, p_b, c_a, p_b, c_b, c_a]);
    }
    out.push(Part::Mesh(m));
    out
}

/// Fast zoomed-out LOD stroke preview for unseen dense pages while background tiles render.
/// Skips Catmull-Rom resampling, triangle-mesh tessellation, and `STROKE_CACHE` churn.
pub fn paint_stroke_lod(painter: &Painter, stroke: &Stroke, page_origin: Pos2, px_per_mm: f32) {
    let n = stroke.samples.len();
    if n == 0
        || !px_per_mm.is_finite()
        || px_per_mm <= 0.0
        || !page_origin.x.is_finite()
        || !page_origin.y.is_finite()
    {
        return;
    }
    let col = ink_color(stroke.color).to_egui();
    let w = (stroke.base_width_mm * px_per_mm).max(0.75);
    if n == 1 {
        let s = &stroke.samples[0];
        painter.circle_filled(
            Pos2::new(
                page_origin.x + s.x * px_per_mm,
                page_origin.y + s.y * px_per_mm,
            ),
            w * 0.5,
            col,
        );
        return;
    }
    let step = (n / 8).max(1);
    let mut pts = Vec::with_capacity((n / step) + 2);
    let mut i = 0;
    while i < n - 1 {
        let s = &stroke.samples[i];
        pts.push(Pos2::new(
            page_origin.x + s.x * px_per_mm,
            page_origin.y + s.y * px_per_mm,
        ));
        i += step;
    }
    let last = &stroke.samples[n - 1];
    pts.push(Pos2::new(
        page_origin.x + last.x * px_per_mm,
        page_origin.y + last.y * px_per_mm,
    ));
    painter.add(egui::Shape::line(pts, EguiStroke::new(w, col)));
}

/// The area a filled stroke encloses, relative to the page origin.
fn fill_part(stroke: &Stroke, px_per_mm: f32) -> Option<Part> {
    let color = ink_color(stroke.fill_color()?).to_egui();
    let quads = crate::model::shapes::fill_outline(&centre_line(stroke));
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(quads.len() * 4);
    mesh.indices.reserve(quads.len() * 6);
    for quad in &quads {
        let i = mesh.vertices.len() as u32;
        for &(x, y) in quad {
            mesh.colored_vertex(Pos2::new(x * px_per_mm, y * px_per_mm), color);
        }
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    }
    (!mesh.indices.is_empty()).then_some(Part::Mesh(mesh))
}

/// A dashed, dotted or dash-dot stroke, relative to the page origin.
fn dashed_parts(stroke: &Stroke, px_per_mm: f32, selected_highlight: bool) -> Vec<Part> {
    let line = centre_line(stroke);
    let width = (stroke.base_width_mm * px_per_mm).max(1.0);
    let color = ink_color(stroke.color).to_egui();
    let screen = |pts: &[(f32, f32)]| -> Vec<Pos2> {
        pts.iter()
            .map(|&(x, y)| Pos2::new(x * px_per_mm, y * px_per_mm))
            .collect()
    };
    let mut out = Vec::new();
    if selected_highlight {
        out.push(Part::Line {
            pts: screen(&line),
            width: width + 3.0,
            color: Color32::from_rgba_unmultiplied(0, 122, 255, 85),
        });
    }
    for dash in crate::model::shapes::apply_dash(&line, false, stroke.dash, stroke.base_width_mm) {
        if dash.len() >= 2 {
            out.push(Part::Line {
                pts: screen(&dash),
                width,
                color,
            });
        }
    }
    out
}

/// The fill and dashes of the stroke being drawn right now (its solid line is drawn elsewhere).
pub fn paint_live_style(painter: &Painter, stroke: &Stroke, page_origin: Pos2, px_per_mm: f32) {
    let mut parts: Vec<Part> = fill_part(stroke, px_per_mm).into_iter().collect();
    if stroke.dash != crate::model::ink::DashStyle::Solid && stroke.samples.len() >= 2 {
        parts.extend(dashed_parts(stroke, px_per_mm, false));
    }
    emit_parts(painter, &parts, page_origin);
}

/// Paint a committed stroke. Tessellation is cached per stroke and only redone when the
/// stroke geometry, colour or zoom changes, so idle frames cost almost nothing.
pub fn paint_stroke(
    painter: &Painter,
    stroke: &Stroke,
    page_origin: Pos2,
    px_per_mm: f32,
    selected_highlight: bool,
) {
    if stroke.samples.is_empty()
        || !px_per_mm.is_finite()
        || px_per_mm <= 0.0
        || !page_origin.x.is_finite()
        || !page_origin.y.is_finite()
    {
        return;
    }
    let key = stroke_key(stroke, px_per_mm, selected_highlight);
    STROKE_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let frame = c.0;
        let entry = c.1.entry(stroke.id).or_insert_with(|| CacheEntry {
            key: (0, 0, 0, 0, 0, 0, 0, false),
            parts: Vec::new(),
            last_used: frame,
        });
        if entry.key != key || entry.parts.is_empty() {
            entry.parts =
                tessellate_stroke(Some(painter.ctx()), stroke, px_per_mm, selected_highlight);
            entry.key = key;
        }
        entry.last_used = frame;
        emit_parts(painter, &entry.parts, page_origin);
    });
}

/// Incremental live preview for active strokes: uses persistent `LiveBrushBuffer` for textured
/// brushes so 250 Hz pointer motion only stamps newly stabilized samples, falling back cleanly
/// for vector tools.
pub fn paint_live_stroke(painter: &Painter, stroke: &Stroke, page_origin: Pos2, px_per_mm: f32) {
    if !is_textured(stroke)
        || stroke.samples.len() <= 2
        || !px_per_mm.is_finite()
        || px_per_mm <= 0.0
        || !page_origin.x.is_finite()
        || !page_origin.y.is_finite()
    {
        paint_stroke_uncached(painter, stroke, page_origin, px_per_mm, false);
        return;
    }

    use crate::engine::graphite::{LiveBrushBuffer, Sample};
    struct LiveState {
        buf: LiveBrushBuffer,
        tex: egui::TextureHandle,
        samples_scratch: Vec<Sample>,
        patch_scratch: Vec<u8>,
    }
    thread_local! {
        static LIVE_BRUSH: std::cell::RefCell<Option<LiveState>> = const { std::cell::RefCell::new(None) };
    }

    let color = ink_color(stroke.color).to_egui();
    let rgb = [color.r(), color.g(), color.b()];
    let alpha = color.a();
    let first = &stroke.samples[0];
    let seed = (first.x.to_bits() as u64) << 32
        ^ first.y.to_bits() as u64
        ^ first.timestamp_ms.rotate_left(17);
    let imported = stroke.brush.and_then(crate::model::brushes::get);
    let brush: &crate::engine::graphite::StampBrush = imported
        .as_deref()
        .unwrap_or_else(|| stroke.pencil_grade.brush());

    let split = stroke.samples.len().saturating_sub(2);
    let mut fallback = false;
    LIVE_BRUSH.with(|cell| {
        let mut opt = cell.borrow_mut();
        let needs_new = match opt.as_ref() {
            Some(st) => !st.buf.matches(
                seed,
                px_per_mm,
                stroke.base_width_mm,
                rgb,
                alpha,
                brush.wet_edge > 0.0,
            ),
            None => true,
        };
        let fill_samples = |dst: &mut Vec<Sample>| {
            dst.clear();
            dst.reserve(stroke.samples.len());
            for s in stroke.samples.iter() {
                dst.push(Sample {
                    x: s.x,
                    y: s.y,
                    pressure: s.pressure,
                    tilt_x: s.tilt_x,
                    tilt_y: s.tilt_y,
                    t_ms: s.timestamp_ms,
                });
            }
        };
        if needs_new {
            let mut samples_scratch = opt
                .as_mut()
                .map(|st| std::mem::take(&mut st.samples_scratch))
                .unwrap_or_default();
            let patch_scratch = opt
                .as_mut()
                .map(|st| std::mem::take(&mut st.patch_scratch))
                .unwrap_or_default();
            fill_samples(&mut samples_scratch);
            let mut buf = LiveBrushBuffer::new(
                samples_scratch[0],
                stroke.base_width_mm,
                rgb,
                alpha,
                brush,
                px_per_mm,
                seed,
            );
            let _ = buf.update(&samples_scratch[..split], &samples_scratch[split..], brush);
            if let Some(img) =
                crate::engine::pdf_view::safe_color_image_rgba([buf.w, buf.h], &buf.rgba)
                && let Some(tex) = crate::engine::pdf_view::safe_load_texture(
                    painter.ctx(),
                    "live-pencil-stroke",
                    img,
                    egui::TextureOptions::LINEAR,
                )
            {
                *opt = Some(LiveState {
                    buf,
                    tex,
                    samples_scratch,
                    patch_scratch,
                });
            } else {
                fallback = true;
            }
        } else if let Some(st) = opt.as_mut() {
            fill_samples(&mut st.samples_scratch);
            let (dirty, resized) = st.buf.update(
                &st.samples_scratch[..split],
                &st.samples_scratch[split..],
                brush,
            );
            let Some(last) = st.samples_scratch.last() else {
                fallback = true;
                return;
            };
            let lx = last.x * px_per_mm;
            let ly = last.y * px_per_mm;
            if lx < st.buf.ox
                || ly < st.buf.oy
                || lx > st.buf.ox + st.buf.w as f32 * st.buf.down
                || ly > st.buf.oy + st.buf.h as f32 * st.buf.down
            {
                fallback = true;
                return;
            }
            if resized {
                if let Some(img) = crate::engine::pdf_view::safe_color_image_rgba(
                    [st.buf.w, st.buf.h],
                    &st.buf.rgba,
                ) && st.buf.w <= crate::engine::pdf_view::MAX_GPU_TEXTURE_SIDE
                    && st.buf.h <= crate::engine::pdf_view::MAX_GPU_TEXTURE_SIDE
                {
                    st.tex.set(img, egui::TextureOptions::LINEAR);
                } else {
                    fallback = true;
                }
            } else if let Some([x0, y0, x1, y1]) = dirty {
                let rw = x1 - x0 + 1;
                let rh = y1 - y0 + 1;
                st.patch_scratch.clear();
                st.patch_scratch.reserve(rw * rh * 4);
                for y in y0..=y1 {
                    let s_i = (y * st.buf.w + x0) * 4;
                    st.patch_scratch
                        .extend_from_slice(&st.buf.rgba[s_i..s_i + rw * 4]);
                }
                if let Some(img) =
                    crate::engine::pdf_view::safe_color_image_rgba([rw, rh], &st.patch_scratch)
                    && x0 + rw <= st.tex.resolution()[0]
                    && y0 + rh <= st.tex.resolution()[1]
                {
                    st.tex
                        .set_partial([x0, y0], img, egui::TextureOptions::LINEAR);
                } else {
                    fallback = true;
                }
            }
        }
        if !fallback && let Some(st) = opt.as_ref() {
            let min = Pos2::new(st.buf.ox, st.buf.oy) + page_origin.to_vec2();
            let rect = egui::Rect::from_min_size(
                min,
                Vec2::new(st.buf.w as f32 * st.buf.down, st.buf.h as f32 * st.buf.down),
            );
            let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(st.tex.id(), rect, uv, Color32::WHITE);
        }
    });

    if fallback {
        paint_stroke_uncached(painter, stroke, page_origin, px_per_mm, false);
    }
}

/// O(1) per-frame live preview for non-textured vector strokes (`FountainPen`, `BallpointPen`,
/// `BrushPen`, `Fineliner`, `Calligraphy`, `Highlighter`). Caches tessellation for the settled prefix
/// without tapering internal chunk joins so dynamic stylus pressure expresses instantaneously on frame #1.
/// Zero-clone real-time handwriting preview: avoids cloning `0..N` samples and avoids O(N) AABB
/// recomputation on every frame during active stylus capture.
pub fn paint_live_samples_fast(
    painter: &Painter,
    samples: &[StrokeSample],
    predicted: Option<StrokeSample>,
    tool: PenTool,
    color: crate::model::ink::RgbaColor,
    base_width_mm: f32,
    pencil_grade: crate::engine::graphite::PencilGrade,
    brush: Option<uuid::Uuid>,
    page_origin: Pos2,
    px_per_mm: f32,
) {
    if samples.is_empty() || px_per_mm <= 0.0 {
        return;
    }
    let total_len = samples.len() + usize::from(predicted.is_some());

    // Zero-streak live highlighter path (handles every sample count 1..N):
    // - 2-point straight lines draw a crisp flat-chisel quad mesh.
    // - Freehand strokes rasterize through the exact same max-coverage capsule SDF into one
    //   reusable GPU texture (`LIVE_HL_TEX`) so live highlighting NEVER streaks or pops on lift.
    if tool == PenTool::Highlighter {
        let c_egui = ink_color(color).to_egui();
        let half_w = (base_width_mm * px_per_mm * 0.5).max(1.0);
        if total_len == 1 {
            let s = samples[0];
            if sample_is_finite(&s) {
                painter.circle_filled(
                    Pos2::new(
                        page_origin.x + s.x * px_per_mm,
                        page_origin.y + s.y * px_per_mm,
                    ),
                    half_w,
                    c_egui,
                );
            }
            return;
        }
        if samples.len() == 2 && predicted.is_none() {
            let p0 = Pos2::new(samples[0].x * px_per_mm, samples[0].y * px_per_mm);
            let p1 = Pos2::new(samples[1].x * px_per_mm, samples[1].y * px_per_mm);
            let parts = tessellate_straight_highlighter(p0, p1, half_w, c_egui, false);
            emit_parts(painter, &parts, page_origin);
            return;
        }
        let mut live = Vec::with_capacity(total_len);
        live.extend_from_slice(samples);
        if let Some(p) = predicted {
            live.push(p);
        }
        let prepped = prepare_highlighter_points(&live);
        let resampled = if prepped.len() >= 3 {
            catmull_rom_adaptive(&prepped, 2, px_per_mm)
        } else {
            prepped
        };
        // Hardware GPU SDF fast path during active 120/240Hz stylus inking (zero CPU raster/upload).
        if let Some(fmt) = crate::engine::gpu_ink::target_format()
            && !resampled.is_empty()
        {
            let radius_pts = (base_width_mm * px_per_mm * 0.5).max(1.0);
            let pad = radius_pts + 3.0;
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            let mut pts_screen = Vec::with_capacity(resampled.len());
            for s in &resampled {
                let x = s.x * px_per_mm + page_origin.x;
                let y = s.y * px_per_mm + page_origin.y;
                if x.is_finite() && y.is_finite() {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                    pts_screen.push([x, y]);
                }
            }
            let capsules = notesys_renderer::gpu_ink::polyline_to_gpu_capsules(&pts_screen);
            if !capsules.is_empty() && min_x.is_finite() {
                let target = egui::Rect::from_min_max(
                    Pos2::new(min_x - pad, min_y - pad),
                    Pos2::new(max_x + pad, max_y + pad),
                );
                painter.add(crate::engine::gpu_ink::make_gpu_ink_callback(
                    target,
                    capsules,
                    c_egui,
                    radius_pts,
                    notesys_renderer::gpu_ink::GpuInkBrush::Highlighter,
                    0.0,
                    fmt,
                    painter.ctx().cumulative_pass_nr(),
                ));
                return;
            }
        }
        if let Some((r, rect)) = highlighter_raster(&resampled, base_width_mm, c_egui, px_per_mm)
            && let Some(img) =
                crate::engine::pdf_view::safe_color_image_rgba([r.width, r.height], &r.rgba)
        {
            let tex_id = LIVE_HL_TEX.with(|cell| {
                let mut slot = cell.borrow_mut();
                if let Some(tex) = slot.as_mut() {
                    tex.set(img, egui::TextureOptions::LINEAR);
                    Some(tex.id())
                } else {
                    let loaded = crate::engine::pdf_view::safe_load_texture(
                        painter.ctx(),
                        "notesys-live-hl",
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    let id = loaded.as_ref().map(|t| t.id());
                    *slot = loaded;
                    id
                }
            });
            if let Some(tid) = tex_id {
                painter.image(
                    tid,
                    rect.translate(page_origin.to_vec2()),
                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        return;
    }

    // Hardware GPU fast path for live Pencil / Crayon / Watercolour strokes (zero CPU raster/upload).
    if tool == PenTool::Pencil
        && brush.is_none()
        && let Some(fmt) = crate::engine::gpu_ink::target_format()
    {
        let mut live = Vec::with_capacity(total_len);
        live.extend_from_slice(samples);
        if let Some(p) = predicted {
            live.push(p);
        }
        let width_scale = match pencil_grade {
            crate::engine::graphite::PencilGrade::Watercolour => 1.55,
            crate::engine::graphite::PencilGrade::Crayon => 1.25,
            crate::engine::graphite::PencilGrade::SixB => 1.10,
            _ => 1.0,
        };
        let radius_pts = (base_width_mm * px_per_mm * 0.5 * width_scale).max(1.0);
        let pad = radius_pts + 4.0;
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut pts_screen = Vec::with_capacity(live.len());
        for s in &live {
            let x = s.x * px_per_mm + page_origin.x;
            let y = s.y * px_per_mm + page_origin.y;
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                pts_screen.push([x, y]);
            }
        }
        let capsules = notesys_renderer::gpu_ink::polyline_to_gpu_capsules(&pts_screen);
        if !capsules.is_empty() && min_x.is_finite() {
            let target = egui::Rect::from_min_max(
                Pos2::new(min_x - pad, min_y - pad),
                Pos2::new(max_x + pad, max_y + pad),
            );
            let first = samples[0];
            let seed = ((first.x.to_bits() ^ first.y.to_bits()) & 0xFFFF) as f32 * 0.01;
            let c_ink = ink_color(color);
            let c_egui = Color32::from_rgba_unmultiplied(c_ink.r, c_ink.g, c_ink.b, c_ink.a);
            painter.add(crate::engine::gpu_ink::make_gpu_ink_callback(
                target,
                capsules,
                c_egui,
                radius_pts,
                crate::engine::gpu_ink::gpu_brush_for_pencil(pencil_grade),
                seed,
                fmt,
                painter.ctx().cumulative_pass_nr(),
            ));
            return;
        }
    }

    // Custom imported brush stamps or tiny strokes (<4 samples): build compact preview directly.
    if tool == PenTool::Pencil || brush.is_some() || total_len < 4 {
        let mut live = Vec::with_capacity(total_len);
        live.extend_from_slice(samples);
        if let Some(p) = predicted {
            live.push(p);
        }
        let mut preview = Stroke::new(tool, color, base_width_mm, live);
        preview.pencil_grade = pencil_grade;
        preview.brush = brush;
        paint_live_vector_stroke(painter, &preview, page_origin, px_per_mm);
        return;
    }

    // Ultra-low-latency zero-clone vector pen path:
    // Settled prefix geometry is frozen into screen-space `Arc<Mesh>` chunks so painting the
    // growing stroke never clones previously tessellated vertices (strictly O(1) per stylus packet).
    const TAIL: usize = 5;
    const CHUNK_FREEZE_VERTS: usize = 512;
    struct FastLiveState {
        sig: (u32, u32, u64, u32, u32, u8, u32, u32),
        settled_len: usize,
        last_radius_px: Option<f32>,
        frozen_chunks: Vec<std::sync::Arc<Mesh>>,
        active_chunk: Mesh,
    }
    thread_local! {
        static FAST_LIVE_CACHE: std::cell::RefCell<Option<FastLiveState>> = const { std::cell::RefCell::new(None) };
    }

    let first = samples[0];
    let c_ink = ink_color(color);
    let sig = (
        first.x.to_bits(),
        first.y.to_bits(),
        first.timestamp_ms,
        px_per_mm.to_bits(),
        u32::from_le_bytes([c_ink.r, c_ink.g, c_ink.b, c_ink.a]),
        tool as u8,
        page_origin.x.to_bits(),
        page_origin.y.to_bits(),
    );
    let target_settled = samples.len().saturating_sub(TAIL);
    let mut frozen_to_draw: Vec<std::sync::Arc<Mesh>> = Vec::new();
    let mut active_to_draw: Option<Mesh> = None;
    let mut tail_start = 0usize;
    let mut boundary_r: Option<f32> = None;

    FAST_LIVE_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let reset = match guard.as_ref() {
            Some(st) => st.sig != sig || target_settled < st.settled_len,
            None => true,
        };
        if reset {
            *guard = Some(FastLiveState {
                sig,
                settled_len: 0,
                last_radius_px: None,
                frozen_chunks: Vec::new(),
                active_chunk: Mesh::default(),
            });
        }
        if let Some(st) = guard.as_mut() {
            if target_settled > st.settled_len {
                let chunk_start = st.settled_len.saturating_sub(1);
                let chunk_end = target_settled;
                if chunk_end > chunk_start + 1 {
                    let is_first = st.settled_len == 0;
                    let mut chunk_vec = Vec::with_capacity(chunk_end - chunk_start);
                    chunk_vec.extend_from_slice(&samples[chunk_start..chunk_end]);
                    let chunk_stroke = Stroke {
                        id: uuid::Uuid::nil(),
                        tool,
                        color,
                        base_width_mm,
                        pencil_grade,
                        brush,
                        audio_clip_id: None,
                        audio_offset_ms: None,
                        dash: Default::default(),
                        fill: 0,
                        layer_id: None,
                        group_id: None,
                        z_layer: 0,
                        aabb: crate::model::ink::Aabb::empty(),
                        samples: chunk_vec.into(),
                    };
                    let (parts, end_r) = tessellate_stroke_ex(
                        None,
                        &chunk_stroke,
                        px_per_mm,
                        false,
                        is_first,
                        false,
                        st.last_radius_px,
                    );
                    let off = page_origin.to_vec2();
                    for part in parts {
                        if let Part::Mesh(mut m) = part {
                            m.translate(off);
                            let base = st.active_chunk.vertices.len() as u32;
                            st.active_chunk.vertices.extend_from_slice(&m.vertices);
                            st.active_chunk
                                .indices
                                .extend(m.indices.iter().map(|i| base + *i));
                            if st.active_chunk.vertices.len() >= CHUNK_FREEZE_VERTS {
                                let finished = std::mem::take(&mut st.active_chunk);
                                st.frozen_chunks.push(std::sync::Arc::new(finished));
                            }
                        }
                    }
                    st.last_radius_px = end_r;
                    st.settled_len = chunk_end;
                }
            }
            if !st.frozen_chunks.is_empty() || !st.active_chunk.vertices.is_empty() {
                frozen_to_draw.reserve(st.frozen_chunks.len());
                for chunk in &st.frozen_chunks {
                    frozen_to_draw.push(std::sync::Arc::clone(chunk));
                }
                if !st.active_chunk.vertices.is_empty() {
                    active_to_draw = Some(st.active_chunk.clone());
                }
                tail_start = st.settled_len.saturating_sub(1);
                boundary_r = st.last_radius_px;
            }
        }
    });

    for chunk in frozen_to_draw {
        painter.add(egui::Shape::mesh(chunk));
    }
    if let Some(mesh) = active_to_draw {
        painter.add(egui::Shape::mesh(mesh));
    }

    let tail_slice = &samples[tail_start..];
    let mut tail_vec = Vec::with_capacity(tail_slice.len() + usize::from(predicted.is_some()));
    tail_vec.extend_from_slice(tail_slice);
    if let Some(p) = predicted {
        tail_vec.push(p);
    }
    let tail_stroke = Stroke {
        id: uuid::Uuid::nil(),
        tool,
        color,
        base_width_mm,
        pencil_grade,
        brush,
        audio_clip_id: None,
        audio_offset_ms: None,
        dash: Default::default(),
        fill: 0,
        layer_id: None,
        group_id: None,
        z_layer: 0,
        aabb: crate::model::ink::Aabb::empty(),
        samples: tail_vec.into(),
    };
    let (tail_parts, _) = tessellate_stroke_ex(
        None,
        &tail_stroke,
        px_per_mm,
        false,
        tail_start == 0,
        false,
        boundary_r,
    );
    emit_parts(painter, &tail_parts, page_origin);
}

pub fn paint_live_vector_stroke(
    painter: &Painter,
    stroke: &Stroke,
    page_origin: Pos2,
    px_per_mm: f32,
) {
    if stroke.samples.is_empty() || px_per_mm <= 0.0 {
        return;
    }
    if is_textured(stroke) {
        paint_live_stroke(painter, stroke, page_origin, px_per_mm);
        return;
    }
    if stroke.tool == PenTool::Highlighter || stroke.samples.len() < 8 {
        let (parts, _) = tessellate_stroke_ex(
            Some(painter.ctx()),
            stroke,
            px_per_mm,
            false,
            true,
            false,
            None,
        );
        emit_parts(painter, &parts, page_origin);
        return;
    }

    // Incremental O(1)-per-sample streaming commit for all vector pens.
    const TAIL: usize = 4;
    struct LiveVecState {
        sig: (u32, u32, u64, u32, u32, u8),
        settled_len: usize,
        prefix_mesh: Mesh,
        last_radius_px: Option<f32>,
    }
    thread_local! {
        static LIVE_VEC: std::cell::RefCell<Option<LiveVecState>> = const { std::cell::RefCell::new(None) };
    }

    let first = &stroke.samples[0];
    let color = ink_color(stroke.color).to_egui();
    let color_packed = u32::from_le_bytes([color.r(), color.g(), color.b(), color.a()]);
    let tool_id = (stroke.tool as u8) | (u8::from(midpoint_bezier_mode()) << 7);
    let sig = (
        first.x.to_bits(),
        first.y.to_bits(),
        first.timestamp_ms
            ^ (px_per_mm.to_bits() as u64).rotate_left(17)
            ^ (u64::from(first.twist.to_bits()) << 32),
        stroke.base_width_mm.to_bits(),
        color_packed,
        tool_id,
    );

    let n = stroke.samples.len();
    let target_settled = n.saturating_sub(TAIL);
    let mut prefix_mesh_to_draw: Option<Mesh> = None;
    let mut tail_start = 0usize;
    let mut boundary_r: Option<f32> = None;

    LIVE_VEC.with(|cell| {
        let mut opt = cell.borrow_mut();
        let reset = match opt.as_ref() {
            Some(st) => st.sig != sig || st.settled_len > target_settled,
            None => true,
        };
        if reset {
            *opt = Some(LiveVecState {
                sig,
                settled_len: 0,
                prefix_mesh: Mesh::default(),
                last_radius_px: None,
            });
        }
        if let Some(st) = opt.as_mut() {
            // Append settled chunks incrementally (O(1) per sample) without tapering internal joints.
            if target_settled >= st.settled_len + 2 {
                let is_first_chunk = st.settled_len == 0;
                let slice_start = st.settled_len.saturating_sub(1);
                let chunk_end = target_settled;
                if chunk_end > slice_start + 1 {
                    let sub_stroke = Stroke {
                        id: stroke.id,
                        tool: stroke.tool,
                        color: stroke.color,
                        base_width_mm: stroke.base_width_mm,
                        pencil_grade: stroke.pencil_grade,
                        brush: stroke.brush,
                        audio_clip_id: None,
                        audio_offset_ms: None,
                        dash: Default::default(),
                        fill: 0,
                        layer_id: stroke.layer_id,
                        group_id: stroke.group_id,
                        z_layer: stroke.z_layer,
                        aabb: stroke.aabb,
                        samples: stroke.samples[slice_start..chunk_end].to_vec().into(),
                    };
                    let (parts, end_r) = tessellate_stroke_ex(
                        None,
                        &sub_stroke,
                        px_per_mm,
                        false,
                        is_first_chunk,
                        false,
                        st.last_radius_px,
                    );
                    for part in parts {
                        if let Part::Mesh(m) = part {
                            let base = st.prefix_mesh.vertices.len() as u32;
                            st.prefix_mesh.vertices.extend_from_slice(&m.vertices);
                            st.prefix_mesh
                                .indices
                                .extend(m.indices.iter().map(|i| base + *i));
                        }
                    }
                    st.last_radius_px = end_r;
                    st.settled_len = chunk_end;
                }
            }
            if !st.prefix_mesh.vertices.is_empty() {
                prefix_mesh_to_draw = Some(st.prefix_mesh.clone());
                tail_start = st.settled_len.saturating_sub(1);
                boundary_r = st.last_radius_px;
            }
        }
    });

    if let Some(mut mesh) = prefix_mesh_to_draw {
        mesh.translate(page_origin.to_vec2());
        painter.add(egui::Shape::mesh(mesh));
    }

    let tail_slice = &stroke.samples[tail_start..];
    let tail_stroke = Stroke {
        id: stroke.id,
        tool: stroke.tool,
        color: stroke.color,
        base_width_mm: stroke.base_width_mm,
        pencil_grade: stroke.pencil_grade,
        brush: stroke.brush,
        audio_clip_id: None,
        audio_offset_ms: None,
        dash: Default::default(),
        fill: 0,
        layer_id: stroke.layer_id,
        group_id: stroke.group_id,
        z_layer: stroke.z_layer,
        aabb: stroke.aabb,
        samples: tail_slice.to_vec().into(),
    };
    let (tail_parts, _) = tessellate_stroke_ex(
        None,
        &tail_stroke,
        px_per_mm,
        false,
        tail_start == 0,
        false,
        boundary_r,
    );
    emit_parts(painter, &tail_parts, page_origin);
}

/// Paint without touching the cache (live in-progress strokes and tiny previews).
pub fn paint_stroke_uncached(
    painter: &Painter,
    stroke: &Stroke,
    page_origin: Pos2,
    px_per_mm: f32,
    selected_highlight: bool,
) {
    if stroke.samples.is_empty()
        || !px_per_mm.is_finite()
        || px_per_mm <= 0.0
        || !page_origin.x.is_finite()
        || !page_origin.y.is_finite()
    {
        return;
    }
    let parts = tessellate_stroke(Some(painter.ctx()), stroke, px_per_mm, selected_highlight);
    emit_parts(painter, &parts, page_origin);
}

/// Pencil and imported-brush strokes are drawn from a rendered texture, everything else from triangles.
pub fn is_textured(stroke: &Stroke) -> bool {
    stroke.tool == PenTool::Pencil || stroke.brush.is_some()
}

/// What one committed stroke is made of when drawn by the GPU path, in physical pixels relative to
/// the page origin, appended to `items` (and `images` for textured strokes). Runs without an egui
/// context, so a worker thread can call it; the page theme must already be set with `set_dark_ink`
/// on that thread.
pub fn stroke_items(
    stroke: &Stroke,
    px_per_mm: f32,
    ppp: f32,
    tess: &mut egui::epaint::Tessellator,
    items: &mut Vec<super::inkraster::Item>,
    images: &mut Vec<super::inkraster::Image>,
) {
    use super::inkraster::{Image, Item, Tri, mesh_to_tris};
    let mut tris: Vec<Tri> = Vec::new();
    for part in tessellate_stroke(None, stroke, px_per_mm, false) {
        match part {
            Part::Mesh(m) => mesh_to_tris(&m, [0.0, 0.0], ppp, &mut tris),
            Part::Line { pts, width, color } => {
                let mut m = Mesh::default();
                tess.tessellate_shape(
                    egui::Shape::line(pts, EguiStroke::new(width, color)),
                    &mut m,
                );
                mesh_to_tris(&m, [0.0, 0.0], ppp, &mut tris);
            }
            Part::Circle { center, r, color } => {
                let mut m = Mesh::default();
                tess.tessellate_shape(egui::Shape::circle_filled(center, r, color), &mut m);
                mesh_to_tris(&m, [0.0, 0.0], ppp, &mut tris);
            }
            Part::RawRaster { raster, rect } => {
                items.extend(tris.drain(..).filter(Tri::may_draw).map(Item::Tri));
                let mut px = Vec::with_capacity(raster.width * raster.height);
                for c in raster.rgba.as_chunks::<4>().0 {
                    px.push(Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]).to_array());
                }
                images.push(Image {
                    w: raster.width,
                    h: raster.height,
                    px,
                });
                items.push(Item::Img {
                    img: images.len() - 1,
                    rect: [
                        rect.min.x * ppp,
                        rect.min.y * ppp,
                        rect.max.x * ppp,
                        rect.max.y * ppp,
                    ],
                });
            }
            Part::Raster { .. } | Part::GpuInk { .. } => {}
        }
    }
    items.extend(tris.into_iter().filter(Tri::may_draw).map(Item::Tri));
}

pub(crate) fn tessellate_stroke(
    ctx: Option<&egui::Context>,
    stroke: &Stroke,
    px_per_mm: f32,
    selected_highlight: bool,
) -> Vec<Part> {
    if !px_per_mm.is_finite() || px_per_mm <= 0.0 || stroke.samples.is_empty() {
        return Vec::new();
    }
    let has_bad = stroke.samples.iter().any(|s| {
        !s.x.is_finite()
            || !s.y.is_finite()
            || !s.pressure.is_finite()
            || !s.tilt_x.is_finite()
            || !s.tilt_y.is_finite()
    });
    let mut parts = Vec::new();
    parts.extend(fill_part(stroke, px_per_mm));
    if stroke.dash != crate::model::ink::DashStyle::Solid && stroke.samples.len() >= 2 {
        parts.extend(dashed_parts(stroke, px_per_mm, selected_highlight));
        return parts;
    }
    let line = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if has_bad {
            let clean: Vec<StrokeSample> = stroke
                .samples
                .iter()
                .filter(|s| s.x.is_finite() && s.y.is_finite())
                .map(|s| StrokeSample {
                    x: s.x,
                    y: s.y,
                    pressure: if s.pressure.is_finite() {
                        s.pressure.clamp(0.0, 1.0)
                    } else {
                        0.5
                    },
                    tilt_x: if s.tilt_x.is_finite() { s.tilt_x } else { 0.0 },
                    tilt_y: if s.tilt_y.is_finite() { s.tilt_y } else { 0.0 },
                    timestamp_ms: s.timestamp_ms,
                    twist: if s.twist.is_finite() { s.twist } else { 0.0 },
                })
                .collect();
            if clean.is_empty() {
                return Vec::new();
            }
            let mut sanitized = stroke.clone();
            sanitized.samples = std::sync::Arc::new(clean);
            tessellate_stroke_ex(
                ctx,
                &sanitized,
                px_per_mm,
                selected_highlight,
                true,
                true,
                None,
            )
            .0
        } else {
            tessellate_stroke_ex(ctx, stroke, px_per_mm, selected_highlight, true, true, None).0
        }
    }))
    .unwrap_or_default();
    if parts.is_empty() {
        return line;
    }
    parts.extend(line);
    parts
}

fn tessellate_stroke_ex(
    ctx: Option<&egui::Context>,
    stroke: &Stroke,
    px_per_mm: f32,
    selected_highlight: bool,
    taper_start: bool,
    taper_end: bool,
    prev_radius_px: Option<f32>,
) -> (Vec<Part>, Option<f32>) {
    let mut out: Vec<Part> = Vec::new();
    let color = ink_color(stroke.color).to_egui();
    let to_screen =
        |x_mm: f32, y_mm: f32| -> Pos2 { Pos2::new(x_mm * px_per_mm, y_mm * px_per_mm) };

    // Single stationary tap (`single_dot`) with strict IEEE-754 finiteness guard
    if stroke.samples.len() == 1 {
        let s = stroke.samples[0];
        if !sample_is_finite(&s) {
            return (out, prev_radius_px);
        }
        if is_textured(stroke) {
            let p = match ctx {
                Some(c) => pencil_parts(
                    c,
                    stroke,
                    &stroke.samples,
                    color,
                    px_per_mm,
                    selected_highlight,
                ),
                None => pencil_raster(stroke, &stroke.samples, color, px_per_mm)
                    .map(|(raster, rect)| vec![Part::RawRaster { raster, rect }])
                    .unwrap_or_default(),
            };
            return (p, None);
        }
        let r = (compute_sample_radius_mm_ex(
            stroke.tool,
            stroke.base_width_mm,
            &stroke.samples,
            0,
            false,
            false,
        ) * px_per_mm)
            .max(1.0);
        let center = to_screen(s.x, s.y);
        if !center.x.is_finite() || !center.y.is_finite() {
            return (out, prev_radius_px);
        }
        if selected_highlight {
            out.push(Part::Circle {
                center,
                r: r + 2.5,
                color: crate::ui::theme::accent_color().gamma_multiply(0.47),
            });
        }
        out.push(Part::Circle { center, r, color });
        return (out, Some(r));
    }

    // Explicit `long_dot` capsule micro-stroke handling (2-sample micro-drags: umlauts, i-dots, periods)
    if stroke.samples.len() == 2 && stroke.tool != PenTool::Highlighter && !is_textured(stroke) {
        let (a, b) = (stroke.samples[0], stroke.samples[1]);
        if !sample_is_finite(&a) || !sample_is_finite(&b) {
            return (out, prev_radius_px);
        }
        let p0 = to_screen(a.x, a.y);
        let p1 = to_screen(b.x, b.y);
        if !p0.x.is_finite() || !p0.y.is_finite() || !p1.x.is_finite() || !p1.y.is_finite() {
            return (out, prev_radius_px);
        }
        let r0 = (compute_sample_radius_mm_ex(
            stroke.tool,
            stroke.base_width_mm,
            &stroke.samples,
            0,
            false,
            false,
        ) * px_per_mm)
            .max(0.9);
        let r1 = (compute_sample_radius_mm_ex(
            stroke.tool,
            stroke.base_width_mm,
            &stroke.samples,
            1,
            false,
            false,
        ) * px_per_mm)
            .max(0.9);
        let d = p1 - p0;
        let len = d.length();
        if selected_highlight {
            out.push(Part::Circle {
                center: p0,
                r: r0 + 2.5,
                color: crate::ui::theme::accent_color().gamma_multiply(0.47),
            });
            out.push(Part::Circle {
                center: p1,
                r: r1 + 2.5,
                color: crate::ui::theme::accent_color().gamma_multiply(0.47),
            });
        }
        out.push(Part::Circle {
            center: p0,
            r: r0,
            color,
        });
        if len > 0.25 {
            out.push(Part::Circle {
                center: p1,
                r: r1,
                color,
            });
            let nrm = Vec2::new(-d.y / len, d.x / len);
            let mut m = Mesh::default();
            m.vertices.extend_from_slice(&[
                Vertex {
                    pos: p0 + nrm * r0,
                    uv: Pos2::ZERO,
                    color,
                },
                Vertex {
                    pos: p0 - nrm * r0,
                    uv: Pos2::ZERO,
                    color,
                },
                Vertex {
                    pos: p1 + nrm * r1,
                    uv: Pos2::ZERO,
                    color,
                },
                Vertex {
                    pos: p1 - nrm * r1,
                    uv: Pos2::ZERO,
                    color,
                },
            ]);
            m.indices.extend_from_slice(&[0, 1, 2, 1, 3, 2]);
            out.push(Part::Mesh(m));
        }
        return (out, Some(r1));
    }

    let subdivisions = if crate::perf::is_low_power() {
        if px_per_mm > 8.0 { 3 } else { 2 }
    } else if px_per_mm > 6.0 {
        4
    } else if px_per_mm > 2.5 {
        3
    } else {
        2
    };

    let resampled = if stroke.tool == PenTool::Highlighter && stroke.samples.len() == 2 {
        stroke
            .samples
            .iter()
            .copied()
            .filter(sample_is_finite)
            .collect()
    } else if midpoint_bezier_mode() {
        midpoint_quadratic_resample(&stroke.samples, subdivisions, px_per_mm)
    } else {
        catmull_rom_adaptive(&stroke.samples, subdivisions, px_per_mm)
    };
    if resampled.len() < 2 {
        return (out, prev_radius_px);
    }

    if stroke.tool == PenTool::Highlighter {
        let half_w = (stroke.base_width_mm * px_per_mm * 0.5).max(1.0);
        if stroke.samples.len() == 2 && resampled.len() == 2 {
            let p0 = to_screen(resampled[0].x, resampled[0].y);
            let p1 = to_screen(resampled[1].x, resampled[1].y);
            return (
                tessellate_straight_highlighter(p0, p1, half_w, color, selected_highlight),
                Some(half_w),
            );
        }
        let p = match ctx {
            Some(c) => {
                highlighter_parts(c, stroke, &resampled, color, px_per_mm, selected_highlight)
            }
            None => highlighter_raster(&resampled, stroke.base_width_mm, color, px_per_mm)
                .map(|(raster, rect)| vec![Part::RawRaster { raster, rect }])
                .unwrap_or_default(),
        };
        return (p, Some(half_w));
    }

    if is_textured(stroke) {
        let p = match ctx {
            Some(c) => pencil_parts(c, stroke, &resampled, color, px_per_mm, selected_highlight),
            None => pencil_raster(stroke, &resampled, color, px_per_mm)
                .map(|(raster, rect)| vec![Part::RawRaster { raster, rect }])
                .unwrap_or_default(),
        };
        return (p, None);
    }

    // Build a smooth variable-width triangle-strip ribbon mesh (single exact pre-reservation).
    let n = resampled.len();
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(n * 4 + 96);
    mesh.indices.reserve(n * 18 + 256);
    let mut halo_mesh = if selected_highlight {
        let mut hm = Mesh::default();
        hm.vertices.reserve(n * 2);
        hm.indices.reserve(n * 6);
        Some(hm)
    } else {
        None
    };
    // Per-sample screen positions and radii (px) computed once in stack SmallVecs.
    // Opaque vector pens keep solid stroke alpha so endcap discs and sharp joins never double-blend.
    let mut pts_px: smallvec::SmallVec<[Pos2; 128]> = smallvec::SmallVec::with_capacity(n);
    let mut radii: smallvec::SmallVec<[f32; 128]> = smallvec::SmallVec::with_capacity(n);
    let min_r_px = match stroke.tool {
        PenTool::BrushPen | PenTool::Calligraphy => 0.45,
        PenTool::Fineliner => 0.55,
        _ => 0.65,
    };
    for (i, s) in resampled.iter().enumerate() {
        pts_px.push(to_screen(s.x, s.y));
        let prof = compute_sample_profile(
            stroke.tool,
            stroke.base_width_mm,
            &resampled,
            i,
            taper_start,
            taper_end,
        );
        radii.push((prof.radius_mm * px_per_mm).max(min_r_px));
    }
    if let Some(prev_r) = prev_radius_px {
        radii[0] = prev_r;
    }
    let mut seg_lens: smallvec::SmallVec<[f32; 128]> =
        smallvec::SmallVec::with_capacity(n.saturating_sub(1));
    for i in 1..n {
        seg_lens.push((pts_px[i] - pts_px[i - 1]).length());
    }
    if !matches!(stroke.tool, PenTool::Pencil | PenTool::Fineliner) {
        let slope = match stroke.tool {
            PenTool::Calligraphy => 0.55_f32,
            PenTool::BrushPen => 0.36_f32,
            PenTool::FountainPen => 0.28_f32,
            _ => 0.22_f32,
        };
        for i in 1..n {
            let md = (seg_lens[i - 1] * slope).max(0.04);
            radii[i] = radii[i].clamp(radii[i - 1] - md, radii[i - 1] + md);
        }
        for i in (0..n - 1).rev() {
            let md = (seg_lens[i] * slope).max(0.04);
            radii[i] = radii[i].clamp(radii[i + 1] - md, radii[i + 1] + md);
        }
    }
    let is_pencil_tool = stroke.tool == PenTool::Pencil;
    let is_calligraphy = stroke.tool == PenTool::Calligraphy;
    let feathered_ribbon = px_per_mm >= 1.8 && !crate::perf::is_low_power();
    let feather_px = match stroke.tool {
        PenTool::Fineliner => 0.30_f32,
        PenTool::Calligraphy => 0.38_f32,
        _ => 0.50_f32,
    };
    let [base_r_col, base_g_col, base_b_col, base_a_u8] = color.to_srgba_unmultiplied();
    let base_alpha_f = base_a_u8 as f32;

    let mut dirs: smallvec::SmallVec<[Vec2; 128]> = smallvec::SmallVec::with_capacity(n);
    for i in 0..n {
        let cur = pts_px[i];
        let tangent = if i == 0 {
            (pts_px[1] - cur).normalized()
        } else if i == n - 1 {
            (cur - pts_px[n - 2]).normalized()
        } else {
            let t = pts_px[i + 1] - pts_px[i - 1];
            if t.length_sq() > 1e-6 {
                t.normalized()
            } else {
                Vec2::X
            }
        };

        let normal = Vec2::new(-tangent.y, tangent.x);
        dirs.push(if is_calligraphy && (i == 0 || i == n - 1) {
            let (nib_sin, nib_cos) = nib_angle_deg(resampled[i].twist).to_radians().sin_cos();
            let nib_axis = Vec2::new(nib_cos, nib_sin);
            let aligned = if nib_axis.dot(normal) < 0.0 {
                -nib_axis
            } else {
                nib_axis
            };
            let blended = normal * 0.35 + aligned * 0.65;
            if blended.length_sq() > 1e-5 {
                blended.normalized()
            } else {
                normal
            }
        } else {
            normal
        });
    }

    // Width, taper and direction above use every sample; the mesh only needs the points that shape
    // its outline. Pencil keeps them all because its grain changes from point to point.
    let tolerance = if is_pencil_tool {
        0.0
    } else {
        ribbon_tolerance_px()
    };
    let mut next = 0;
    while next < n {
        let i = next;
        next = next_ribbon_point(&pts_px, &radii, &dirs, i, tolerance);
        let cur = pts_px[i];
        let r_px = radii[i];
        let offset_dir = dirs[i];

        let vert_color = if is_pencil_tool {
            let grain = ((i * 37) % 100) as f32 * 0.0025;
            let a = (base_alpha_f * (0.72 + grain)).min(255.0) as u8;
            Color32::from_rgba_unmultiplied(base_r_col, base_g_col, base_b_col, a)
        } else {
            color
        };

        if feathered_ribbon {
            let core = (r_px - feather_px).max(0.12);
            let outer = r_px + feather_px;
            let base_idx = mesh.vertices.len() as u32;
            let fringe = Color32::TRANSPARENT;
            for (off, col) in [
                (outer, fringe),
                (core, vert_color),
                (-core, vert_color),
                (-outer, fringe),
            ] {
                mesh.vertices.push(Vertex {
                    pos: cur + offset_dir * off,
                    uv: Pos2::ZERO,
                    color: col,
                });
            }
            if i > 0 {
                let p = base_idx - 4;
                for k in 0..3u32 {
                    let (p0, p1, c0, c1) = (p + k, p + k + 1, base_idx + k, base_idx + k + 1);
                    mesh.indices.extend_from_slice(&[p0, p1, c0, p1, c1, c0]);
                }
            }
        } else {
            let base_idx = mesh.vertices.len() as u32;
            mesh.vertices.push(Vertex {
                pos: cur + offset_dir * r_px,
                uv: Pos2::ZERO,
                color: vert_color,
            });
            mesh.vertices.push(Vertex {
                pos: cur - offset_dir * r_px,
                uv: Pos2::ZERO,
                color: vert_color,
            });
            if i > 0 {
                let p = base_idx - 2;
                mesh.indices.extend_from_slice(&[
                    p,
                    p + 1,
                    base_idx,
                    p + 1,
                    base_idx + 1,
                    base_idx,
                ]);
            }
        }

        if let Some(hm) = halo_mesh.as_mut() {
            let hr = r_px + 2.5;
            let hc = crate::ui::theme::accent_color().gamma_multiply(0.43);
            let hbase = hm.vertices.len() as u32;
            hm.vertices.push(Vertex {
                pos: cur + offset_dir * hr,
                uv: Pos2::ZERO,
                color: hc,
            });
            hm.vertices.push(Vertex {
                pos: cur - offset_dir * hr,
                uv: Pos2::ZERO,
                color: hc,
            });
            if i > 0 {
                let p0 = hbase - 2;
                let p1 = hbase - 1;
                let c0 = hbase;
                let c1 = hbase + 1;
                hm.indices.extend_from_slice(&[p0, p1, c0, p1, c1, c0]);
            }
        }
    }

    if is_calligraphy {
        // Flat chisel terminals are already cleanly formed by the ribbon end vertices.
    } else if stroke.tool != PenTool::Pencil {
        for i in 0..n {
            let r_px = radii[i];
            let c = pts_px[i];
            let sharp = if i == 0 || i == n - 1 {
                true
            } else if r_px > 1.5 {
                let a = c - pts_px[i - 1];
                let b = pts_px[i + 1] - c;
                let (la, lb) = (seg_lens[i - 1], seg_lens[i]);
                la > 1e-4 && lb > 1e-4 && (a.x * b.x + a.y * b.y) < 0.94 * la * lb
            } else {
                false
            };
            if sharp {
                push_disc(&mut mesh, c, r_px, color);
            }
        }
    } else {
        push_disc(&mut mesh, pts_px[0], radii[0], color);
        push_disc(&mut mesh, pts_px[n - 1], radii[n - 1], color);
    }

    let end_r = radii.last().copied();
    if let Some(hm) = halo_mesh {
        out.push(Part::Mesh(hm));
    }
    out.push(Part::Mesh(mesh));
    (out, end_r)
}

/// How far a ribbon edge may move when a point is left out, in points. Far below what a screen shows.
const RIBBON_TOLERANCE_PX: f32 = 0.05;
/// Most points one ribbon segment may span.
const RIBBON_MAX_SPAN: usize = 12;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_RIBBON_TOLERANCE: std::cell::Cell<f32> =
        const { std::cell::Cell::new(RIBBON_TOLERANCE_PX) };
}

#[inline]
fn ribbon_tolerance_px() -> f32 {
    #[cfg(test)]
    return TEST_RIBBON_TOLERANCE.get();
    #[cfg(not(test))]
    RIBBON_TOLERANCE_PX
}

/// The next point after `from` that the ribbon needs: every point skipped in between has both of its
/// edges within `tolerance` of the straight edges that replace them.
fn next_ribbon_point(
    pts: &[Pos2],
    radii: &[f32],
    dirs: &[Vec2],
    from: usize,
    tolerance: f32,
) -> usize {
    let last = pts.len() - 1;
    let mut best = from + 1;
    if tolerance <= 0.0 || best >= last {
        return best;
    }
    let edges = |i: usize| (pts[i] + dirs[i] * radii[i], pts[i] - dirs[i] * radii[i]);
    let off_line = |p: Pos2, a: Pos2, b: Pos2| {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_sq().max(1e-12)).clamp(0.0, 1.0);
        (p - (a + ab * t)).length_sq()
    };
    let (a0, a1) = edges(from);
    let limit = tolerance * tolerance;
    for end in from + 2..=last.min(from + RIBBON_MAX_SPAN) {
        let (b0, b1) = edges(end);
        let fits = dirs[from].dot(dirs[end]) > 0.5
            && (from + 1..end).all(|k| {
                let (k0, k1) = edges(k);
                off_line(k0, a0, b0) <= limit && off_line(k1, a1, b1) <= limit
            });
        if !fits {
            break;
        }
        best = end;
    }
    best
}

/// Precomputed `(sin(2π/n), cos(2π/n))` for `n = 8..=20` so `push_disc` executes zero trig calls.
const DISC_SIN_COS: [(f32, f32); 13] = [
    (0.707_106_77, 0.707_106_77),
    (0.642_787_64, 0.766_044_44),
    (0.587_785_24, 0.809_017),
    (0.540_640_83, 0.841_253_5),
    (0.5, 0.866_025_4),
    (0.464_723_17, 0.885_456),
    (0.433_883_73, 0.900_968_85),
    (0.406_736_64, 0.913_545_4),
    (0.382_683_43, 0.923_879_5),
    (0.361_241_67, 0.932_472_2),
    (0.342_020_15, 0.939_692_6),
    (0.324_699_46, 0.945_817_23),
    (0.309_017, 0.951_056_54),
];

/// Anti-aliased disc: solid fan out to r-0.5px plus a 1px transparent fringe (zero-trig LUT recurrence).
fn push_disc(mesh: &mut Mesh, c: Pos2, r: f32, color: Color32) {
    let segs = ((r * 1.2) as usize).clamp(8, 16);
    let core = (r - 0.5).max(0.15);
    let outer = r + 0.5;
    let base = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: c,
        uv: Pos2::ZERO,
        color,
    });
    let (ds, dc) = DISC_SIN_COS[segs - 8];
    let (mut cx, mut cy) = (1.0f32, 0.0f32);
    for _ in 0..segs {
        let d = Vec2::new(cx, cy);
        mesh.vertices.push(Vertex {
            pos: c + d * core,
            uv: Pos2::ZERO,
            color,
        });
        mesh.vertices.push(Vertex {
            pos: c + d * outer,
            uv: Pos2::ZERO,
            color: Color32::TRANSPARENT,
        });
        let nx = cx * dc - cy * ds;
        cy = cx * ds + cy * dc;
        cx = nx;
    }
    let n = segs as u32;
    for k in 0..n {
        let (i0, o0) = (base + 1 + 2 * k, base + 2 + 2 * k);
        let nk = (k + 1) % n;
        let (i1, o1) = (base + 1 + 2 * nk, base + 2 + 2 * nk);
        mesh.indices
            .extend_from_slice(&[base, i0, i1, i0, o0, o1, i0, o1, i1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ink::{PenTool, RgbaColor, Stroke, StrokeSample};

    #[test]
    fn tessellate_stroke_rejects_nan_and_inf_without_panicking() {
        let s = Stroke::new(
            PenTool::FountainPen,
            RgbaColor::rgb(10, 10, 10),
            0.5,
            vec![
                StrokeSample {
                    x: f32::NAN,
                    y: 10.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 0,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 20.0,
                    y: f32::INFINITY,
                    pressure: f32::NAN,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 8,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 30.0,
                    y: 40.0,
                    pressure: 0.6,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 16,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 40.0,
                    y: 50.0,
                    pressure: 0.7,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 24,
                    twist: 0.0,
                },
            ],
        );
        let parts = tessellate_stroke(None, &s, 3.0, false);
        assert!(!parts.is_empty());
        assert!(tessellate_stroke(None, &s, f32::NAN, false).is_empty());
    }

    #[test]
    fn freehand_self_crossing_highlighter_never_streaks_or_double_blends_alpha() {
        let mut pts = Vec::new();
        for i in 0..48 {
            let t = i as f32 / 47.0;
            let x = 20.0 + (t * std::f32::consts::TAU * 2.0).sin() * 14.0;
            let y = 20.0 + (t * std::f32::consts::TAU).sin() * 6.0;
            pts.push(StrokeSample {
                x,
                y,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i * 10,
                twist: 0.0,
            });
        }
        let col = Color32::from_rgba_unmultiplied(255, 230, 70, 92);
        let (raster, rect) = highlighter_raster(&pts, 8.0, col, 4.0).expect("rasterized");
        assert!(rect.width() > 20.0 && rect.height() > 10.0);
        let max_a = raster
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3])
            .max()
            .unwrap_or(0);
        let non_zero = raster
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        assert!(non_zero > 200, "stroke must cover interior pixels");
        assert!(
            max_a <= 92,
            "single freehand highlighter stroke must never stack alpha above color.a (got {max_a})"
        );
        assert_eq!(
            max_a, 92,
            "interior pixels should reach exact base highlighter alpha"
        );
    }

    #[test]
    fn straight_highlighter_emits_clean_quad_mesh_and_calligraphy_omits_round_disc_blobs() {
        let straight = Stroke::new(
            PenTool::Highlighter,
            RgbaColor::new(255, 224, 70, 92),
            6.0,
            vec![
                StrokeSample {
                    x: 10.0,
                    y: 20.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 0,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 60.0,
                    y: 20.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 40,
                    twist: 0.0,
                },
            ],
        );
        let hl_parts = tessellate_stroke(None, &straight, 3.0, false);
        assert_eq!(hl_parts.len(), 1);
        assert!(matches!(hl_parts[0], Part::Mesh(_)));

        let callig_pts: Vec<StrokeSample> = (0..12)
            .map(|i| StrokeSample {
                x: 10.0 + i as f32 * 2.0,
                y: 10.0 + (i as f32 * 0.5).sin() * 3.0,
                pressure: 0.7,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i * 12,
                twist: 0.0,
            })
            .collect();
        let callig = Stroke::new(
            PenTool::Calligraphy,
            RgbaColor::rgb(20, 20, 28),
            1.4,
            callig_pts,
        );
        let parts = tessellate_stroke(None, &callig, 3.0, false);
        assert_eq!(parts.len(), 1);
        if let Part::Mesh(ref m) = parts[0] {
            assert!(!m.vertices.is_empty() && !m.indices.is_empty());
        } else {
            panic!("Calligraphy should tessellate to a crisp chisel Mesh");
        }
    }

    #[test]
    fn ink_golden_profiles_produce_finite_non_empty_geometry() {
        let samples: Vec<StrokeSample> = (0..18)
            .map(|i| {
                let t = i as f32 / 17.0;
                StrokeSample {
                    x: 12.0 + t * 54.0,
                    y: 24.0 + (t * std::f32::consts::PI).sin() * 9.0,
                    pressure: 0.25 + 0.65 * (t * std::f32::consts::PI).sin(),
                    tilt_x: 0.12,
                    tilt_y: -0.08,
                    timestamp_ms: i * 10,
                    twist: 0.0,
                }
            })
            .collect();
        for tool in [
            PenTool::FountainPen,
            PenTool::BallpointPen,
            PenTool::BrushPen,
            PenTool::Pencil,
            PenTool::Fineliner,
            PenTool::Calligraphy,
            PenTool::Highlighter,
        ] {
            let stroke = Stroke::new(tool, RgbaColor::rgb(24, 34, 52), 1.2, samples.clone());
            let parts = tessellate_stroke(None, &stroke, 3.0, false);
            assert!(!parts.is_empty(), "{tool:?} produced no geometry");
            for part in &parts {
                if let Part::Mesh(m) = part {
                    assert!(!m.vertices.is_empty() && !m.indices.is_empty());
                    assert!(
                        m.vertices
                            .iter()
                            .all(|v| v.pos.x.is_finite() && v.pos.y.is_finite())
                    );
                }
            }
        }
    }
}
