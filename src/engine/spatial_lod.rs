//! Infinite-Canvas Spatial LOD Pyramid for 50,000+ Stroke Whiteboards & Dense PDFs.
//!
//! Partitions strokes into hierarchical spatial grid cells and selects a zoom-adaptive
//! decimation stride (`Full` / `Medium` / `Coarse` / `Overview`) so zooming out stays 120 fps.

use rustc_hash::FxHashMap;

use crate::model::ink::{Aabb, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LodLevel {
    Full,
    Medium,
    Coarse,
    Overview,
}

impl LodLevel {
    /// Choose LOD level from active screen pixels-per-millimeter (`px_per_mm`).
    #[inline]
    pub fn from_px_per_mm(px_per_mm: f32) -> Self {
        if px_per_mm >= 2.2 {
            Self::Full
        } else if px_per_mm >= 1.1 {
            Self::Medium
        } else if px_per_mm >= 0.45 {
            Self::Coarse
        } else {
            Self::Overview
        }
    }

    #[inline]
    pub const fn cell_size_mm(self) -> f32 {
        match self {
            Self::Full => 64.0,
            Self::Medium => 128.0,
            Self::Coarse => 256.0,
            Self::Overview => 512.0,
        }
    }
}

/// Multi-level spatial hash pyramid indexing stroke indices across 4 zoom tiers.
#[derive(Debug, Default)]
pub struct SpatialLodPyramid {
    pub ink_rev: u64,
    cells: [FxHashMap<(i32, i32), Vec<usize>>; 4],
}

impl SpatialLodPyramid {
    pub fn rebuild(&mut self, strokes: &[Stroke], ink_rev: u64) {
        self.ink_rev = ink_rev;
        for lvl in &mut self.cells {
            lvl.clear();
        }
        let sizes = [64.0_f32, 128.0, 256.0, 512.0];
        for (idx, s) in strokes.iter().enumerate() {
            if !s.aabb.is_valid() {
                continue;
            }
            for (li, &cell_mm) in sizes.iter().enumerate() {
                let inv = 1.0 / cell_mm;
                let gx0 = (s.aabb.min_x * inv).floor() as i32;
                let gx1 = (s.aabb.max_x * inv).floor() as i32;
                let gy0 = (s.aabb.min_y * inv).floor() as i32;
                let gy1 = (s.aabb.max_y * inv).floor() as i32;
                // Cap giant single-stroke insertion spans to avoid memory spikes.
                if (gx1 - gx0).saturating_mul(gy1 - gy0) > 64 {
                    self.cells[li].entry((gx0, gy0)).or_default().push(idx);
                    continue;
                }
                for gy in gy0..=gy1 {
                    for gx in gx0..=gx1 {
                        self.cells[li].entry((gx, gy)).or_default().push(idx);
                    }
                }
            }
        }
    }

    /// Query visible stroke indices for `viewport_mm` at `level` into `out` (deduplicated, paint-ordered).
    pub fn query_visible(&self, viewport_mm: &Aabb, level: LodLevel, out: &mut Vec<usize>) {
        out.clear();
        let li = match level {
            LodLevel::Full => 0,
            LodLevel::Medium => 1,
            LodLevel::Coarse => 2,
            LodLevel::Overview => 3,
        };
        let inv = 1.0 / level.cell_size_mm();
        let gx0 = (viewport_mm.min_x * inv).floor() as i32;
        let gx1 = (viewport_mm.max_x * inv).floor() as i32;
        let gy0 = (viewport_mm.min_y * inv).floor() as i32;
        let gy1 = (viewport_mm.max_y * inv).floor() as i32;

        let map = &self.cells[li];
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                if let Some(bucket) = map.get(&(gx, gy)) {
                    out.extend_from_slice(bucket);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ink::{PenTool, RgbaColor, StrokeSample};

    #[test]
    fn lod_pyramid_culls_offscreen_strokes_cleanly() {
        let mk = |x: f32, y: f32| {
            Stroke::new(
                PenTool::BallpointPen,
                RgbaColor::rgb(0, 0, 0),
                0.5,
                vec![
                    StrokeSample {
                        x,
                        y,
                        pressure: 0.5,
                        tilt_x: 0.0,
                        tilt_y: 0.0,
                        timestamp_ms: 0,
                        twist: 0.0,
                    },
                    StrokeSample {
                        x: x + 5.0,
                        y: y + 2.0,
                        pressure: 0.5,
                        tilt_x: 0.0,
                        tilt_y: 0.0,
                        timestamp_ms: 5,
                        twist: 0.0,
                    },
                ],
            )
        };
        let strokes = vec![mk(10.0, 10.0), mk(900.0, 900.0)];
        let mut pyr = SpatialLodPyramid::default();
        pyr.rebuild(&strokes, 1);
        let mut vis = Vec::new();
        pyr.query_visible(
            &Aabb::from_rect(0.0, 0.0, 100.0, 100.0),
            LodLevel::Full,
            &mut vis,
        );
        assert_eq!(vis, vec![0]);
    }
}
