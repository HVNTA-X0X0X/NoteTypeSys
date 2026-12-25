#![forbid(unsafe_code)]
//! Matrix trail background of the Documents screen: glyphs fall all the time and light up under
//! the pointer.
//!
//! Only lit cells are tracked (`O(lit)` instead of up to 8,640 cells a frame) and drawn as one
//! mesh. It runs at 30 fps, at 10 fps while another window has the focus, and stops when the
//! window is minimised or motion is reduced.

use std::time::Duration;

use egui::{
    Color32, ColorImage, Context, Id, Mesh, Painter, Rect, TextureHandle, TextureOptions,
    epaint::Vertex, pos2,
};

const CELL_W: f32 = 18.0;
const CELL_H: f32 = 22.0;
const MAX_ACTIVE_CELLS: usize = 640;
/// Falling glyphs leave the rest of the cells to the pointer trail.
const MAX_FALLING_CELLS: usize = 320;
const FRAME_FOCUSED: Duration = Duration::from_millis(33);
const FRAME_UNFOCUSED: Duration = Duration::from_millis(100);
/// Brightness of a falling glyph. The pointer trail reaches 1.0.
const FALL_ENERGY: f32 = 0.6;

/// Compact 5x7 bitmap glyphs (16 Matrix-style hex/symbol characters).
const GLYPHS: [[u8; 7]; 16] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // 0
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // 1
    [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F], // 2
    [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E], // 3
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // 4
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // 5
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // 6
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // 7
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // 8
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // 9
    [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // A
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // B
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // C
    [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C], // D
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // E
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // F
];

struct XorShift64(u64);

impl XorShift64 {
    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[inline]
    fn next_glyph(&mut self) -> u8 {
        (self.next_u64() & 0x0F) as u8
    }
}

#[derive(Clone, Copy)]
struct ActiveCell {
    col: u16,
    row: u16,
    glyph: u8,
    energy: f32,
}

/// The head of one falling trail.
struct Fall {
    col: usize,
    /// Position in rows; negative while it waits above the screen.
    y: f32,
    rows_per_second: f32,
}

pub struct MatrixBgState {
    cols: usize,
    rows: usize,
    /// Sparse list of lit trail cells; empty when idle -> 0 per-cell work!
    active: Vec<ActiveCell>,
    /// Index map (`col + row * cols -> index in active`, or `u16::MAX` when unlit) for O(1) impulse merging.
    slot_map: Vec<u16>,
    drops: Vec<Fall>,
    last_cursor: Option<(f32, f32)>,
    last_time: f64,
    rng: XorShift64,
    atlas: Option<TextureHandle>,
}

impl Default for MatrixBgState {
    fn default() -> Self {
        Self {
            cols: 0,
            rows: 0,
            active: Vec::with_capacity(128),
            slot_map: Vec::new(),
            drops: Vec::new(),
            last_cursor: None,
            last_time: -1.0,
            rng: XorShift64(0x9E37_79B9_7F4A_7C15),
            atlas: None,
        }
    }
}

impl MatrixBgState {
    fn ensure_atlas(&mut self, ctx: &Context) -> &TextureHandle {
        self.atlas.get_or_insert_with(|| {
            let w = 16 * 8;
            let h = 8;
            let mut pixels = vec![Color32::TRANSPARENT; w * h];
            for (g_idx, glyph) in GLYPHS.iter().enumerate() {
                for (gy, &bits) in glyph.iter().enumerate() {
                    for gx in 0..5 {
                        if (bits & (1 << (4 - gx))) != 0 {
                            let px = g_idx * 8 + 1 + gx;
                            let py = gy;
                            pixels[py * w + px] = Color32::WHITE;
                        }
                    }
                }
            }
            ctx.load_texture(
                "notesys_matrix_glyph_atlas",
                ColorImage::new([w, h], pixels),
                TextureOptions::NEAREST,
            )
        })
    }

    fn resize_grid(&mut self, cols: usize, rows: usize) {
        if self.cols == cols && self.rows == rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.active.clear();
        self.slot_map.clear();
        self.slot_map.resize(cols * rows, u16::MAX);
        self.drops.clear();
        for i in 0..cols / 3 {
            // Start spread over the height, so the screen is not empty at first.
            let mut drop = self.new_drop();
            drop.y = (i * 7 % (rows * 2)) as f32 - rows as f32;
            self.drops.push(drop);
        }
    }

    fn new_drop(&mut self) -> Fall {
        let r = self.rng.next_u64();
        Fall {
            col: (r as usize >> 8) % self.cols.max(1),
            y: 0.0 - ((r >> 24) as usize % self.rows.max(1)) as f32,
            rows_per_second: 7.0 + ((r >> 40) & 0x07) as f32,
        }
    }

    /// Move the falling trails and light every row their heads passed.
    fn advance_drops(&mut self, dt: f32) {
        for i in 0..self.drops.len() {
            let d = &mut self.drops[i];
            let (col, from) = (d.col, d.y);
            d.y += d.rows_per_second * dt;
            let to = d.y;
            if to >= self.rows as f32 {
                self.drops[i] = self.new_drop();
                continue;
            }
            for row in (from.floor() as i32 + 1).max(0)..=to.floor() as i32 {
                if self.active.len() < MAX_FALLING_CELLS {
                    self.boost_cell(col, row as usize, FALL_ENERGY);
                }
            }
        }
    }

    #[inline]
    fn boost_cell(&mut self, col: usize, row: usize, boost: f32) {
        let flat = row * self.cols + col;
        let Some(&idx) = self.slot_map.get(flat) else {
            return;
        };
        if idx != u16::MAX {
            let cell = &mut self.active[idx as usize];
            if boost > cell.energy {
                cell.energy = boost;
            }
        } else if self.active.len() < MAX_ACTIVE_CELLS {
            let new_idx = self.active.len() as u16;
            self.slot_map[flat] = new_idx;
            self.active.push(ActiveCell {
                col: col as u16,
                row: row as u16,
                glyph: self.rng.next_glyph(),
                energy: boost,
            });
        }
    }

    fn stamp_pointer_segment(&mut self, from: (f32, f32), to: (f32, f32)) {
        let dx = to.0 - from.0;
        let dy = to.1 - from.1;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1.5 && !self.active.is_empty() {
            return;
        }
        let steps = (dist / 14.0).ceil().clamp(1.0, 8.0) as usize;
        let radius = 3.2_f32;
        let radius_sq = radius * radius;
        let r_ceil = radius.ceil() as isize;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let gx = (from.0 + dx * t) / CELL_W;
            let gy = (from.1 + dy * t) / CELL_H;
            let cx = gx as isize;
            let cy = gy as isize;
            let min_x = (cx - r_ceil).max(0) as usize;
            let max_x = (cx + r_ceil)
                .min(self.cols.saturating_sub(1) as isize)
                .max(0) as usize;
            let min_y = (cy - r_ceil).max(0) as usize;
            let max_y = (cy + r_ceil)
                .min(self.rows.saturating_sub(1) as isize)
                .max(0) as usize;
            for row in min_y..=max_y {
                let ddy = row as f32 - gy;
                for col in min_x..=max_x {
                    let ddx = col as f32 - gx;
                    let dist_sq = ddx * ddx + ddy * ddy;
                    if dist_sq <= radius_sq {
                        let boost = 1.0 - (dist_sq / radius_sq).sqrt();
                        if boost > 0.08 {
                            self.boost_cell(col, row, boost);
                        }
                    }
                }
            }
        }
    }

    /// Decay only currently lit cells (O(active), strictly 0 work when idle).
    fn decay_active(&mut self, dt: f32) -> usize {
        let decay = (-dt * 3.4).exp();
        let mut touched = 0usize;
        let mut i = 0;
        while i < self.active.len() {
            touched += 1;
            let cell = &mut self.active[i];
            cell.energy *= decay;
            if cell.energy < 0.045 {
                let dead_flat = cell.row as usize * self.cols + cell.col as usize;
                if let Some(slot) = self.slot_map.get_mut(dead_flat) {
                    *slot = u16::MAX;
                }
                self.active.swap_remove(i);
                if i < self.active.len() {
                    let moved = self.active[i];
                    let moved_flat = moved.row as usize * self.cols + moved.col as usize;
                    if let Some(slot) = self.slot_map.get_mut(moved_flat) {
                        *slot = i as u16;
                    }
                }
                continue;
            }
            if cell.energy > 0.35 && (self.rng.next_u64() & 0x1F) == 0 {
                cell.glyph = self.rng.next_glyph();
            }
            i += 1;
        }
        touched
    }

    fn step_and_paint(&mut self, ctx: &Context, painter: &Painter, rect: Rect) {
        if super::motion::reduced(ctx) || rect.width() < 32.0 || rect.height() < 32.0 {
            self.active.clear();
            return;
        }
        let (focused, hidden) = ctx.input(|i| (i.focused, i.viewport().minimized == Some(true)));
        if hidden {
            return;
        }
        ctx.request_repaint_after(if focused {
            FRAME_FOCUSED
        } else {
            FRAME_UNFOCUSED
        });

        let cols = ((rect.width() / CELL_W).ceil() as usize).clamp(8, 120);
        let rows = ((rect.height() / CELL_H).ceil() as usize).clamp(6, 72);
        self.resize_grid(cols, rows);

        let now = ctx.input(|i| i.time);
        let dt = if self.last_time < 0.0 {
            0.016
        } else {
            ((now - self.last_time) as f32).clamp(0.0, 0.12)
        };
        self.last_time = now;

        let pointer_local = ctx.input(|i| {
            i.pointer
                .hover_pos()
                .filter(|p| rect.contains(*p))
                .map(|p| (p.x - rect.left(), p.y - rect.top()))
        });
        if let Some(pos) = pointer_local {
            let moved = self
                .last_cursor
                .is_none_or(|prev| (pos.0 - prev.0).abs() + (pos.1 - prev.1).abs() >= 2.0);
            if moved {
                let prev = self.last_cursor.unwrap_or(pos);
                self.stamp_pointer_segment(prev, pos);
                self.last_cursor = Some(pos);
            }
        } else {
            self.last_cursor = None;
        }

        let _ = self.decay_active(dt);
        self.advance_drops(dt);
        if self.active.is_empty() {
            return;
        }

        let tex_id = self.ensure_atlas(ctx).id();
        let dark = super::theme::is_dark();
        let accent = super::theme::accent_color();
        let (ar, ag, ab) = (accent.r() as f32, accent.g() as f32, accent.b() as f32);
        let max_alpha = if dark { 84.0_f32 } else { 48.0_f32 };

        // Exact-capacity mesh handed directly to egui (no `.clone()`!).
        let n = self.active.len();
        let mut mesh = Mesh::with_texture(tex_id);
        mesh.vertices.reserve(n * 4);
        mesh.indices.reserve(n * 6);

        for &cell in &self.active {
            let intensity = cell.energy.clamp(0.0, 1.0);
            let core = (intensity - 0.62).max(0.0) * 2.4;
            let r = (ar + (255.0 - ar) * core).clamp(0.0, 255.0) as u8;
            let g = (ag + (255.0 - ag) * core).clamp(0.0, 255.0) as u8;
            let b = (ab + (255.0 - ab) * core).clamp(0.0, 255.0) as u8;
            let a = (intensity * max_alpha).clamp(0.0, 255.0) as u8;
            let color = Color32::from_rgba_unmultiplied(r, g, b, a);

            let px0 = rect.left() + cell.col as f32 * CELL_W + 4.0;
            let px1 = px0 + 10.0;
            let py0 = rect.top() + cell.row as f32 * CELL_H + 4.0;
            let py1 = py0 + 14.0;
            let u0 = (cell.glyph as f32 * 8.0 + 1.0) / 128.0;
            let u1 = (cell.glyph as f32 * 8.0 + 6.0) / 128.0;
            let v0 = 0.0_f32;
            let v1 = 7.0 / 8.0;

            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend_from_slice(&[
                Vertex {
                    pos: pos2(px0, py0),
                    uv: pos2(u0, v0),
                    color,
                },
                Vertex {
                    pos: pos2(px1, py0),
                    uv: pos2(u1, v0),
                    color,
                },
                Vertex {
                    pos: pos2(px1, py1),
                    uv: pos2(u1, v1),
                    color,
                },
                Vertex {
                    pos: pos2(px0, py1),
                    uv: pos2(u0, v1),
                    color,
                },
            ]);
            mesh.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }

        if !mesh.indices.is_empty() {
            painter.with_clip_rect(rect).add(egui::Shape::mesh(mesh));
        }
    }
}

/// Paint the matrix trail background inside `rect`.
pub fn paint_documents_matrix_bg(ctx: &Context, painter: &Painter, rect: Rect) {
    let id = Id::unique("notesys_documents_matrix_bg");
    if !crate::appearance::show_matrix_bg() {
        ctx.data_mut(|d| {
            d.remove_temp::<std::sync::Arc<std::sync::Mutex<MatrixBgState>>>(id);
        });
        return;
    }
    let state = ctx
        .data(|d| d.get_temp::<std::sync::Arc<std::sync::Mutex<MatrixBgState>>>(id))
        .unwrap_or_else(|| {
            let arc = std::sync::Arc::new(std::sync::Mutex::new(MatrixBgState::default()));
            ctx.data_mut(|d| d.insert_temp(id, std::sync::Arc::clone(&arc)));
            arc
        });
    if let Ok(mut guard) = state.lock() {
        guard.step_and_paint(ctx, painter, rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_matrix_does_zero_per_cell_work() {
        let mut st = MatrixBgState::default();
        st.resize_grid(120, 72);
        assert!(st.active.is_empty());
        assert_eq!(st.decay_active(0.033), 0, "idle decay must touch 0 cells");
    }

    #[test]
    fn glyphs_keep_falling_without_a_pointer() {
        let mut st = MatrixBgState::default();
        st.resize_grid(64, 40);
        for frame in 0..3000 {
            let _ = st.decay_active(0.033);
            st.advance_drops(0.033);
            assert!(st.active.len() <= MAX_FALLING_CELLS);
            assert!(frame < 60 || !st.active.is_empty(), "empty at {frame}");
        }
    }

    #[test]
    fn trail_fades_back_to_zero_active_cells() {
        let mut st = MatrixBgState::default();
        st.resize_grid(64, 40);
        st.stamp_pointer_segment((100.0, 100.0), (140.0, 120.0));
        assert!(!st.active.is_empty());
        for _ in 0..80 {
            let _ = st.decay_active(0.033);
        }
        assert!(
            st.active.is_empty(),
            "trails must settle completely to 0% idle CPU"
        );
        assert_eq!(st.decay_active(0.033), 0);
    }
}
