use fusion_ocr_core::Rect;
use serde::{Deserialize, Serialize};

use crate::ir::DiagramPrimitive;

/// Raw stylus sample preserving coordinates, timing, and pressure.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrokePoint {
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub timestamp_ms: u64,
    #[serde(default)]
    pub pressure: f32,
}

/// Complete pen-down to pen-up stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub id: u64,
    pub points: Vec<StrokePoint>,
}

/// Incremental stylus update delivered by the note editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeUpdate {
    pub page_id: u32,
    pub added: Vec<Stroke>,
    pub removed_ids: Vec<u64>,
}

/// Compute the enclosing bounding box over a slice of strokes.
pub fn strokes_bounding_rect(strokes: &[Stroke]) -> Option<Rect> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    for s in strokes {
        for p in &s.points {
            any = true;
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    }
    if any {
        Some(Rect::new(
            min_x,
            min_y,
            (max_x - min_x).max(1.0),
            (max_y - min_y).max(1.0),
        ))
    } else {
        None
    }
}

/// Level 1 immediate (<1 ms) classical geometry classifier for raw stylus strokes.
pub fn classify_stroke_geometry(stroke: &Stroke) -> DiagramPrimitive {
    let pts = &stroke.points;
    if pts.len() < 2 {
        let p = pts.first().copied().unwrap_or(StrokePoint {
            x: 0.0,
            y: 0.0,
            timestamp_ms: 0,
            pressure: 0.5,
        });
        return DiagramPrimitive::Line {
            start: (p.x, p.y),
            end: (p.x, p.y),
        };
    }

    let start = pts[0];
    let end = pts[pts.len() - 1];
    let chord = ((end.x - start.x).powi(2) + (end.y - start.y).powi(2)).sqrt();
    let mut path_len = 0.0f32;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for w in pts.windows(2) {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        path_len += (dx * dx + dy * dy).sqrt();
    }
    for p in pts {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }

    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let diag = (bw * bw + bh * bh).sqrt();
    let closed = chord < diag * 0.25 && path_len > diag * 1.8;

    if closed {
        // Distinguish circle vs rectangle using mean radial distance variance.
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let radii: Vec<f32> = pts
            .iter()
            .map(|p| ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt())
            .collect();
        let mean_r = radii.iter().sum::<f32>() / radii.len() as f32;
        let var_r = radii.iter().map(|r| (r - mean_r).powi(2)).sum::<f32>() / radii.len() as f32;
        let cv = if mean_r > 1e-4 {
            var_r.sqrt() / mean_r
        } else {
            1.0
        };
        if cv < 0.14 {
            return DiagramPrimitive::Circle {
                center: (cx, cy),
                radius: mean_r,
            };
        }
        return DiagramPrimitive::Rectangle {
            bounds: Rect::new(min_x, min_y, bw, bh),
        };
    }

    if path_len > 0.0 && chord / path_len > 0.90 {
        return DiagramPrimitive::Line {
            start: (start.x, start.y),
            end: (end.x, end.y),
        };
    }

    DiagramPrimitive::Label {
        bounds: Rect::new(min_x, min_y, bw, bh),
        text: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_circle_and_line_strokes() {
        let mut circle_pts = Vec::new();
        for i in 0..=36 {
            let a = (i as f32 / 36.0) * std::f32::consts::TAU;
            circle_pts.push(StrokePoint {
                x: 50.0 + 20.0 * a.cos(),
                y: 50.0 + 20.0 * a.sin(),
                timestamp_ms: i * 10,
                pressure: 0.7,
            });
        }
        let c = classify_stroke_geometry(&Stroke {
            id: 1,
            points: circle_pts,
        });
        assert!(matches!(c, DiagramPrimitive::Circle { .. }));

        let line = classify_stroke_geometry(&Stroke {
            id: 2,
            points: vec![
                StrokePoint {
                    x: 0.0,
                    y: 0.0,
                    timestamp_ms: 0,
                    pressure: 0.5,
                },
                StrokePoint {
                    x: 100.0,
                    y: 0.0,
                    timestamp_ms: 20,
                    pressure: 0.5,
                },
            ],
        });
        assert!(matches!(line, DiagramPrimitive::Line { .. }));
    }
}
