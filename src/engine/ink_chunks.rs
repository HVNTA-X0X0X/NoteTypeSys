//! Chunked retained ink display list (`dot-0.6.5` architecture).
//!
//! Strokes on a page are partitioned into immutable chunks of [`CHUNK_SIZE`] (48) strokes,
//! tessellated once at stepped logarithmic LOD scales (`lod_for_scale`) and cached by
//! `(page_id, lod_bucket, dark_ink)`. Adding new strokes only rebuilds the tail incomplete chunk;
//! zooming within an LOD bucket rescales cached geometry in-place; panning frustum-culls whole
//! chunks via their combined AABB; and lasso lifting skips selected IDs without cache churn.

use std::cell::RefCell;

use egui::Painter;
use rustc_hash::{FxHashMap, FxHashSet};
use uuid::Uuid;

use crate::model::ink::{Aabb, PenTool, Stroke};
use crate::model::layers::{DocLayer, is_layer_visible};

use super::smoothing::{
    Part, emit_parts_scaled, is_dark_ink, paint_stroke, set_dark_ink, tessellate_stroke,
};

/// Number of committed strokes grouped into each retained display chunk.
pub const CHUNK_SIZE: usize = 48;

/// Stepped logarithmic LOD bucket for `px_per_mm` so smooth pinch/wheel zoom reuses geometry.
#[inline]
pub fn lod_for_scale(px_per_mm: f32) -> i8 {
    let clamped = px_per_mm.clamp(0.25, 32.0);
    (clamped.ln() * 4.5).round().clamp(-8.0, 18.0) as i8
}

/// Canonical `px_per_mm` used when tessellating strokes for `lod_bucket`.
#[inline]
pub fn bucket_px_per_mm(lod_bucket: i8) -> f32 {
    (f32::from(lod_bucket) / 4.5).exp()
}

#[inline]
fn stroke_fingerprint(s: &Stroke) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    s.id.hash(&mut hasher);
    s.samples.len().hash(&mut hasher);
    s.aabb.min_x.to_bits().hash(&mut hasher);
    s.aabb.max_y.to_bits().hash(&mut hasher);
    [s.color.r, s.color.g, s.color.b, s.color.a].hash(&mut hasher);
    s.base_width_mm.to_bits().hash(&mut hasher);
    let twist = crate::model::ink::twist_key(&s.samples);
    if twist != 0 {
        twist.hash(&mut hasher);
    }
    (s.tool as u8).hash(&mut hasher);
    (s.pencil_grade as u8).hash(&mut hasher);
    (s.dash as u8).hash(&mut hasher);
    s.fill.hash(&mut hasher);
    s.brush.hash(&mut hasher);
    s.layer_id.hash(&mut hasher);
    s.z_layer.hash(&mut hasher);
    crate::engine::smoothing::midpoint_bezier_mode().hash(&mut hasher);
    hasher.finish()
}

struct ChunkStroke {
    id: Uuid,
    is_highlighter: bool,
    layer_id: Option<Uuid>,
    parts: Vec<Part>,
}

struct InkChunk {
    aabb: Aabb,
    fingerprints: Vec<u64>,
    items: Vec<ChunkStroke>,
}

struct PageChunkSet {
    base_px_per_mm: f32,
    dark_ink: bool,
    chunks: Vec<Option<InkChunk>>,
    last_used_frame: u64,
}

thread_local! {
    /// The frame, and the time already spent in it.
    static CHUNK_TIME: std::cell::Cell<(u64, std::time::Duration)> =
        const { std::cell::Cell::new((0, std::time::Duration::ZERO)) };
    static CHUNK_CACHE: RefCell<(u64, FxHashMap<Uuid, PageChunkSet>)> =
        RefCell::new((0, FxHashMap::default()));
}

/// Advance the chunk cache frame counter and evict idle pages cleanly.
pub fn begin_frame() {
    CHUNK_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        guard.0 += 1;
        let frame = guard.0;
        if frame.is_multiple_of(120) && guard.1.len() > 8 {
            guard
                .1
                .retain(|_, v| frame.saturating_sub(v.last_used_frame) < 480);
        }
    });
}

/// Immediately drop cached display chunks for closed pages so memory returns cleanly.
pub fn evict_pages(page_ids: &[Uuid]) {
    if page_ids.is_empty() {
        return;
    }
    CHUNK_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        for id in page_ids {
            guard.1.remove(id);
        }
    });
}

/// Clear all retained page chunks (e.g. when returning to Library with no open tabs).
pub fn clear() {
    CHUNK_CACHE.with(|cell| {
        cell.borrow_mut().1.clear();
    });
}

fn build_chunk(strokes: &[Stroke], base_px_per_mm: f32) -> InkChunk {
    let mut aabb = Aabb::empty();
    let mut fingerprints = Vec::with_capacity(strokes.len());
    let mut items = Vec::with_capacity(strokes.len());
    for s in strokes {
        aabb = aabb.union(&s.aabb);
        fingerprints.push(stroke_fingerprint(s));
        let parts = tessellate_stroke(None, s, base_px_per_mm, false);
        items.push(ChunkStroke {
            id: s.id,
            is_highlighter: s.tool == PenTool::Highlighter,
            layer_id: s.layer_id,
            parts,
        });
    }
    InkChunk {
        aabb,
        fingerprints,
        items,
    }
}

fn paint_chunk_lod_preview(
    painter: &Painter,
    slice: &[Stroke],
    layers: &[DocLayer],
    focus_layer_id: Option<Uuid>,
    page_origin: egui::Pos2,
    px_per_mm: f32,
    view_aabb: &Aabb,
    want_highlighter: bool,
) {
    let off = page_origin.to_vec2();
    for s in slice {
        if (s.tool == PenTool::Highlighter) != want_highlighter
            || !is_layer_visible(layers, focus_layer_id, s.layer_id)
            || !s.aabb.intersects(view_aabb)
            || s.samples.is_empty()
        {
            continue;
        }
        let col = super::smoothing::ink_color(s.color).to_egui();
        let w = (s.base_width_mm * px_per_mm).max(1.0);
        let n = s.samples.len();
        if n == 1 {
            let p = egui::Pos2::new(s.samples[0].x * px_per_mm, s.samples[0].y * px_per_mm) + off;
            painter.circle_filled(p, w * 0.5, col);
        } else {
            let first = s.samples[0];
            let mid = s.samples[n / 2];
            let last = s.samples[n - 1];
            let pts = if n >= 4 {
                vec![
                    egui::Pos2::new(first.x * px_per_mm, first.y * px_per_mm) + off,
                    egui::Pos2::new(mid.x * px_per_mm, mid.y * px_per_mm) + off,
                    egui::Pos2::new(last.x * px_per_mm, last.y * px_per_mm) + off,
                ]
            } else {
                vec![
                    egui::Pos2::new(first.x * px_per_mm, first.y * px_per_mm) + off,
                    egui::Pos2::new(last.x * px_per_mm, last.y * px_per_mm) + off,
                ]
            };
            painter.add(egui::Shape::line(pts, egui::Stroke::new(w, col)));
        }
    }
}

/// Paint visible strokes for a page using immutable 48-stroke chunks with stepped LOD reuse,
/// chunk-level frustum culling, and O(1) `skip_ids` exclusion for selected/lifted strokes.
#[allow(clippy::too_many_arguments)]
pub fn draw_page_vector_pass(
    painter: &Painter,
    page_id: Uuid,
    strokes: &[Stroke],
    layers: &[DocLayer],
    focus_layer_id: Option<Uuid>,
    page_origin: egui::Pos2,
    px_per_mm: f32,
    dark_ink: bool,
    view_aabb: &Aabb,
    selected_ids: Option<&FxHashSet<Uuid>>,
) {
    if strokes.is_empty() || px_per_mm <= 0.0 {
        return;
    }
    let lod = lod_for_scale(px_per_mm);
    let base_px = bucket_px_per_mm(lod);
    let num_chunks = strokes.len().div_ceil(CHUNK_SIZE);

    let prev_dark = is_dark_ink();
    set_dark_ink(dark_ink);
    CHUNK_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let frame = guard.0;
        let entry = guard.1.entry(page_id).or_insert_with(|| PageChunkSet {
            base_px_per_mm: base_px,
            dark_ink,
            chunks: Vec::with_capacity(num_chunks),
            last_used_frame: frame,
        });

        // Hysteresis LOD reuse: keep existing chunks scaled smoothly across active zoom ticks
        // and only invalidate when ratio drifts outside 0.72..=1.40 or dark mode flips.
        let ratio = px_per_mm / entry.base_px_per_mm.max(0.01);
        if entry.dark_ink != dark_ink || !(0.72..=1.40).contains(&ratio) {
            entry.base_px_per_mm = base_px;
            entry.dark_ink = dark_ink;
            entry.chunks.clear();
        }
        let scale_ratio = px_per_mm / entry.base_px_per_mm;
        entry.last_used_frame = frame;

        if entry.chunks.len() > num_chunks {
            entry.chunks.truncate(num_chunks);
        } else if entry.chunks.len() < num_chunks {
            entry.chunks.resize_with(num_chunks, || None);
        }

        // Time-sliced frustum-culled chunk building (<= 2.0 ms on the UI thread for all pages that
        // are drawn in a frame together).
        const CHUNK_BUDGET: std::time::Duration = std::time::Duration::from_micros(2000);
        let build_t0 = std::time::Instant::now();
        let (mut spent_in, mut spent) = CHUNK_TIME.get();
        if spent_in != frame {
            (spent_in, spent) = (frame, std::time::Duration::ZERO);
        }
        let mut building = std::time::Duration::ZERO;
        let mut deferred_visible: Vec<usize> = Vec::new();
        for ci in 0..num_chunks {
            let start = ci * CHUNK_SIZE;
            let end = (start + CHUNK_SIZE).min(strokes.len());
            let slice = &strokes[start..end];
            if let Some(Some(ch)) = entry.chunks.get(ci) {
                let matches = ch.fingerprints.len() == slice.len()
                    && ch
                        .fingerprints
                        .iter()
                        .zip(slice.iter())
                        .all(|(&fp, st)| fp == stroke_fingerprint(st));
                if matches {
                    continue;
                }
                entry.chunks[ci] = None;
            }
            let mut slice_aabb = Aabb::empty();
            for s in slice {
                slice_aabb = slice_aabb.union(&s.aabb);
            }
            if slice_aabb.intersects(view_aabb) {
                if spent + building < CHUNK_BUDGET {
                    entry.chunks[ci] = Some(build_chunk(slice, entry.base_px_per_mm));
                    building = build_t0.elapsed();
                } else {
                    deferred_visible.push(ci);
                }
            }
        }
        CHUNK_TIME.set((spent_in, spent + building));
        if !deferred_visible.is_empty() {
            painter.ctx().request_repaint();
        }

        // Pass 1: Highlighter underlay chunks inside frustum.
        for (ci, chunk_opt) in entry.chunks.iter().enumerate() {
            let Some(chunk) = chunk_opt.as_ref() else {
                if deferred_visible.contains(&ci) {
                    let start = ci * CHUNK_SIZE;
                    let end = (start + CHUNK_SIZE).min(strokes.len());
                    paint_chunk_lod_preview(
                        painter,
                        &strokes[start..end],
                        layers,
                        focus_layer_id,
                        page_origin,
                        px_per_mm,
                        view_aabb,
                        true,
                    );
                }
                continue;
            };
            if !chunk.aabb.intersects(view_aabb) {
                continue;
            }
            for (si, item) in chunk.items.iter().enumerate() {
                if !item.is_highlighter || !is_layer_visible(layers, focus_layer_id, item.layer_id)
                {
                    continue;
                }
                let s = &strokes[ci * CHUNK_SIZE + si];
                if !s.aabb.intersects(view_aabb) {
                    continue;
                }
                if selected_ids.is_some_and(|set| set.contains(&item.id)) {
                    paint_stroke(painter, s, page_origin, px_per_mm, true);
                    continue;
                }
                if item
                    .parts
                    .iter()
                    .any(|p| matches!(p, Part::RawRaster { .. }))
                {
                    paint_stroke(painter, s, page_origin, px_per_mm, false);
                } else {
                    emit_parts_scaled(painter, &item.parts, page_origin, scale_ratio);
                }
            }
        }

        // Pass 2: Opaque ink chunks inside frustum.
        for (ci, chunk_opt) in entry.chunks.iter().enumerate() {
            let Some(chunk) = chunk_opt.as_ref() else {
                if deferred_visible.contains(&ci) {
                    let start = ci * CHUNK_SIZE;
                    let end = (start + CHUNK_SIZE).min(strokes.len());
                    paint_chunk_lod_preview(
                        painter,
                        &strokes[start..end],
                        layers,
                        focus_layer_id,
                        page_origin,
                        px_per_mm,
                        view_aabb,
                        false,
                    );
                }
                continue;
            };
            if !chunk.aabb.intersects(view_aabb) {
                continue;
            }
            for (si, item) in chunk.items.iter().enumerate() {
                if item.is_highlighter || !is_layer_visible(layers, focus_layer_id, item.layer_id) {
                    continue;
                }
                let s = &strokes[ci * CHUNK_SIZE + si];
                if !s.aabb.intersects(view_aabb) {
                    continue;
                }
                if selected_ids.is_some_and(|set| set.contains(&item.id)) {
                    paint_stroke(painter, s, page_origin, px_per_mm, true);
                    continue;
                }
                if item
                    .parts
                    .iter()
                    .any(|p| matches!(p, Part::RawRaster { .. }))
                {
                    paint_stroke(painter, s, page_origin, px_per_mm, false);
                } else {
                    emit_parts_scaled(painter, &item.parts, page_origin, scale_ratio);
                }
            }
        }
    });
    set_dark_ink(prev_dark);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ink::{RgbaColor, StrokeSample};

    fn dummy_stroke(y: f32) -> Stroke {
        let mk = |x: f32, pressure: f32, t: u64| StrokeSample {
            x,
            y,
            pressure,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: t,
            twist: 0.0,
        };
        Stroke::new(
            PenTool::FountainPen,
            RgbaColor::new(0, 0, 0, 255),
            1.2,
            vec![mk(10.0, 0.5, 0), mk(30.0, 0.7, 16), mk(50.0, 0.6, 32)],
        )
    }

    #[test]
    fn lod_buckets_quantize_smoothly_and_keep_positive_scale() {
        let b1 = lod_for_scale(2.0);
        let b2 = lod_for_scale(2.05);
        assert_eq!(b1, b2);
        assert!(bucket_px_per_mm(b1) > 0.2);
    }

    #[test]
    fn chunk_prefix_reuse_and_skip_ids_render_without_panics() {
        let ctx = egui::Context::default();
        let pid = Uuid::new_v4();
        let mut strokes: Vec<Stroke> = (0..(CHUNK_SIZE + 5))
            .map(|i| dummy_stroke(10.0 + i as f32 * 2.0))
            .collect();
        let mut skip = FxHashSet::default();
        skip.insert(strokes[2].id);
        let view = Aabb::from_rect(0.0, 0.0, 200.0, 300.0);

        ctx.run_pass(Default::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            draw_page_vector_pass(
                &painter,
                pid,
                &strokes,
                &[],
                None,
                egui::Pos2::ZERO,
                2.0,
                false,
                &view,
                Some(&skip),
            );
        })
        .textures_delta
        .clear();

        // Append one more stroke and re-render: chunk 0 remains intact.
        strokes.push(dummy_stroke(160.0));
        ctx.run_pass(Default::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            draw_page_vector_pass(
                &painter,
                pid,
                &strokes,
                &[],
                None,
                egui::Pos2::ZERO,
                2.04,
                false,
                &view,
                None,
            );
        })
        .textures_delta
        .clear();
        assert!(CHUNK_CACHE.with(|c| c.borrow().1.contains_key(&pid)));
        evict_pages(&[pid]);
        assert!(CHUNK_CACHE.with(|c| !c.borrow().1.contains_key(&pid)));
        clear();
        assert!(CHUNK_CACHE.with(|c| c.borrow().1.is_empty()));
    }
}
