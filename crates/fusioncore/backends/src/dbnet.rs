use std::collections::VecDeque;

use fusion_ocr_core::{Point2D, Quad, Rect};

use crate::DetectedRegion;

/// Expand a `Quad` outward along its own axes using a DBNet-style unclip ratio, so a tilted line
/// stays tilted instead of collapsing to its bounding rectangle.
pub fn unclip_quad(quad: Quad, unclip_ratio: f32) -> Quad {
    let (w, h) = quad.side_lengths();
    if w < 1e-3 || h < 1e-3 {
        return quad;
    }
    // The probability map marks a shrunken text core; this is the offset that undoes it.
    let distance = quad.area() * unclip_ratio / (2.0 * (w + h));
    let unit = |a: Point2D, b: Point2D, len: f32| ((b.x - a.x) / len, (b.y - a.y) / len);
    let (ux, uy) = unit(quad.top_left, quad.top_right, w);
    let (vx, vy) = unit(quad.top_left, quad.bottom_left, h);
    let shift = |p: Point2D, su: f32, sv: f32| {
        Point2D::new(
            p.x + distance * (su * ux + sv * vx),
            p.y + distance * (su * uy + sv * vy),
        )
    };
    Quad::new(
        shift(quad.top_left, -1.0, -1.0),
        shift(quad.top_right, 1.0, -1.0),
        shift(quad.bottom_right, 1.0, 1.0),
        shift(quad.bottom_left, -1.0, 1.0),
    )
}

/// Fit a tight oriented 4-point `Quad` around a pixel cloud using PCA covariance eigenvectors.
pub fn fit_oriented_quad(points: &[(f32, f32)]) -> Quad {
    if points.is_empty() {
        return Quad::from_rect(Rect::new(0.0, 0.0, 0.0, 0.0));
    }
    let n = points.len() as f32;
    let mx = points.iter().map(|p| p.0).sum::<f32>() / n;
    let my = points.iter().map(|p| p.1).sum::<f32>() / n;

    let mut cxx = 0.0f32;
    let mut cxy = 0.0f32;
    let mut cyy = 0.0f32;
    for &(x, y) in points {
        let dx = x - mx;
        let dy = y - my;
        cxx += dx * dx;
        cxy += dx * dy;
        cyy += dy * dy;
    }

    // Principal axis angle: 0.5 * atan2(2 * cxy, cxx - cyy)
    let angle = if (cxx - cyy).abs() < 1e-6 && cxy.abs() < 1e-6 {
        0.0
    } else {
        0.5 * (2.0 * cxy).atan2(cxx - cyy)
    };
    let (sin_a, cos_a) = angle.sin_cos();

    // Project onto principal axes (u = major, v = minor).
    let mut min_u = f32::INFINITY;
    let mut max_u = f32::NEG_INFINITY;
    let mut min_v = f32::INFINITY;
    let mut max_v = f32::NEG_INFINITY;
    for &(x, y) in points {
        let dx = x - mx;
        let dy = y - my;
        let u = dx * cos_a + dy * sin_a;
        let v = -dx * sin_a + dy * cos_a;
        min_u = min_u.min(u);
        max_u = max_u.max(u);
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }

    // Pad by half a pixel to cover pixel extents.
    min_u -= 0.5;
    max_u += 0.5;
    min_v -= 0.5;
    max_v += 0.5;

    let to_world =
        |u: f32, v: f32| Point2D::new(mx + u * cos_a - v * sin_a, my + u * sin_a + v * cos_a);
    let tl = to_world(min_u, min_v);
    let tr = to_world(max_u, min_v);
    let br = to_world(max_u, max_v);
    let bl = to_world(min_u, max_v);
    Quad::new(tl, tr, br, bl)
}

/// Middle of a text region in every fourth pixel column, leaving out columns where it touches a
/// neighbouring line. Also returns the usual thickness of the region.
fn trace_centre(pts: &[(f32, f32)], min_x: usize, max_x: usize) -> (Vec<Point2D>, f32) {
    let mut columns = vec![(0u32, 0.0f32); max_x - min_x + 1];
    for &(x, y) in pts {
        let c = &mut columns[x as usize - min_x];
        *c = (c.0 + 1, c.1 + y);
    }
    let mut thickness: Vec<u32> = columns.iter().map(|c| c.0).collect();
    thickness.sort_unstable();
    let usual = thickness[thickness.len() / 2] as f32;
    let centre = columns
        .iter()
        .enumerate()
        .step_by(4)
        .filter(|(_, c)| c.0 as f32 >= 0.5 * usual && c.0 as f32 <= 1.5 * usual)
        .map(|(i, c)| Point2D::new((min_x + i) as f32 + 0.5, c.1 / c.0 as f32))
        .collect();
    (centre, usual)
}

/// Extract text region quads from a DBNet++ probability map `[height, width]` in `[0.0, 1.0]`.
pub fn extract_quads_from_prob_map(
    prob_map: &[f32],
    width: usize,
    height: usize,
    threshold: f32,
    box_threshold: f32,
    unclip_ratio: f32,
    min_size: f32,
) -> Vec<DetectedRegion> {
    if width == 0 || height == 0 || prob_map.len() < width * height {
        return Vec::new();
    }

    let mut visited = vec![false; width * height];
    let mut regions = Vec::new();
    let mut queue = VecDeque::new();

    for y in 0..height {
        for x in 0..width {
            let start_idx = y * width + x;
            if visited[start_idx] || prob_map[start_idx] < threshold {
                continue;
            }
            visited[start_idx] = true;
            queue.push_back((x, y));

            let mut min_x = x;
            let mut max_x = x;
            let mut min_y = y;
            let mut max_y = y;
            let mut score_sum = 0.0f32;
            let mut pts = Vec::new();

            while let Some((cx, cy)) = queue.pop_front() {
                let idx = cy * width + cx;
                score_sum += prob_map[idx];
                pts.push((cx as f32 + 0.5, cy as f32 + 0.5));
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);

                for (nx, ny) in [
                    (cx.wrapping_sub(1), cy),
                    (cx + 1, cy),
                    (cx, cy.wrapping_sub(1)),
                    (cx, cy + 1),
                ] {
                    if nx < width && ny < height {
                        let nidx = ny * width + nx;
                        if !visited[nidx] && prob_map[nidx] >= threshold {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }

            let rw = (max_x - min_x + 1) as f32;
            let rh = (max_y - min_y + 1) as f32;
            let avg_score = score_sum / pts.len().max(1) as f32;
            if rw >= min_size && rh >= min_size && avg_score >= box_threshold {
                // The principal axis of a short blob follows letter shapes rather than the text
                // direction, and a tall one (vertical text) must not be turned on its side.
                let oriented = (pts.len() >= 8 && rw > rh)
                    .then(|| fit_oriented_quad(&pts))
                    .filter(|q| {
                        let (w, h) = q.side_lengths();
                        w > 3.0 * h && q.angle_degrees().abs() > 0.5
                    });
                let raw_quad = if let Some(q) = oriented {
                    q
                } else {
                    Quad::new(
                        Point2D::new(min_x as f32, min_y as f32),
                        Point2D::new((max_x + 1) as f32, min_y as f32),
                        Point2D::new((max_x + 1) as f32, (max_y + 1) as f32),
                        Point2D::new(min_x as f32, (max_y + 1) as f32),
                    )
                };
                let expanded = if unclip_ratio > 1.0 {
                    unclip_quad(raw_quad, unclip_ratio)
                } else {
                    raw_quad
                };
                let (centre, thickness) = trace_centre(&pts, min_x, max_x);
                regions.push(DetectedRegion {
                    quad: expanded,
                    score: avg_score,
                    centre,
                    // The detector marks a core of the line, which the box grows again.
                    thickness: thickness * unclip_ratio.max(1.0),
                });
            }
        }
    }

    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_two_connected_components_as_quads() {
        let w = 40;
        let h = 20;
        let mut map = vec![0.05f32; w * h];
        for y in 2..7 {
            for x in 3..20 {
                map[y * w + x] = 0.92;
            }
        }
        for y in 12..17 {
            for x in 5..30 {
                map[y * w + x] = 0.88;
            }
        }
        let regions = extract_quads_from_prob_map(&map, w, h, 0.3, 0.5, 1.2, 3.0);
        assert_eq!(regions.len(), 2);
        assert!(regions[0].score > 0.85);
        assert!(regions[0].quad.bounding_rect().width > 17.0);
    }

    #[test]
    fn unclip_keeps_tilt() {
        let q = Quad::new(
            Point2D::new(0.0, 0.0),
            Point2D::new(100.0, 20.0),
            Point2D::new(98.0, 30.0),
            Point2D::new(-2.0, 10.0),
        );
        let e = unclip_quad(q, 1.6);
        assert!((e.angle_degrees() - q.angle_degrees()).abs() < 0.1);
        assert!(e.side_lengths().1 > q.side_lengths().1 + 4.0);
    }

    #[test]
    fn pca_fits_45_degree_tilted_bar() {
        let mut pts = Vec::new();
        for i in 0..20 {
            let x = 10.0 + i as f32;
            let y = 10.0 + i as f32;
            pts.push((x, y));
            pts.push((x + 1.0, y));
        }
        let q = fit_oriented_quad(&pts);
        let ang = q.angle_degrees().abs();
        assert!((ang - 45.0).abs() < 3.0, "expected ~45 deg, got {ang}");
    }
}
