use fusion_ocr_core::{ImageBuffer, Rect};

/// Detect hollow rectangular diagram frames (boxes/containers) using border-ink
/// vs interior-whitespace ratio.
pub fn detect_diagram_boxes(bin_gray: &ImageBuffer, region: Rect) -> Vec<Rect> {
    let x0 = (region.x.floor() as u32).min(bin_gray.width);
    let y0 = (region.y.floor() as u32).min(bin_gray.height);
    let x1 = (region.right().ceil() as u32).min(bin_gray.width);
    let y1 = (region.bottom().ceil() as u32).min(bin_gray.height);
    let rw = x1.saturating_sub(x0);
    let rh = y1.saturating_sub(y0);
    if rw < 30 || rh < 24 {
        return Vec::new();
    }

    // Candidate horizontal top/bottom edges (>= 55% dark ink over a contiguous span).
    let mut h_edges: Vec<(u32, u32, u32)> = Vec::new(); // (y, start_x, end_x)
    for y in y0..y1 {
        let row = bin_gray.row(y);
        let mut x = x0;
        while x < x1 {
            if row[x as usize] < 128 {
                let s = x;
                while x < x1 && row[x as usize] < 128 {
                    x += 1;
                }
                if x - s >= 28 {
                    h_edges.push((y, s, x));
                }
            } else {
                x += 1;
            }
        }
    }

    let mut boxes = Vec::new();
    for i in 0..h_edges.len() {
        let (ty, tx0, tx1) = h_edges[i];
        for &(by, bx0, bx1) in &h_edges[i + 1..] {
            if by <= ty + 16 {
                continue;
            }
            if (tx0 as i32 - bx0 as i32).abs() <= 4 && (tx1 as i32 - bx1 as i32).abs() <= 4 {
                let lx = tx0.max(bx0);
                let rx = (tx1.min(bx1)).saturating_sub(1);
                let left_ink = (ty..=by)
                    .filter(|&y| bin_gray.row(y)[lx as usize] < 128)
                    .count() as f32
                    / (by - ty + 1) as f32;
                let right_ink = (ty..=by)
                    .filter(|&y| bin_gray.row(y)[rx as usize] < 128)
                    .count() as f32
                    / (by - ty + 1) as f32;
                if left_ink >= 0.70 && right_ink >= 0.70 {
                    let cand = Rect::new(
                        lx as f32,
                        ty as f32,
                        (rx - lx + 1) as f32,
                        (by - ty + 1) as f32,
                    );
                    if !boxes.iter().any(|b: &Rect| b.iou(&cand) > 0.6) {
                        boxes.push(cand);
                    }
                    break;
                }
            }
        }
    }
    boxes
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    #[test]
    fn detects_hollow_diagram_rectangle() {
        let w = 100u32;
        let h = 80u32;
        let mut data = vec![255u8; (w * h) as usize];
        for x in 20..80 {
            data[(20 * w + x) as usize] = 0;
            data[(55 * w + x) as usize] = 0;
        }
        for y in 20..=55 {
            data[(y * w + 20) as usize] = 0;
            data[(y * w + 79) as usize] = 0;
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let boxes = detect_diagram_boxes(&img, Rect::new(0.0, 0.0, w as f32, h as f32));
        assert_eq!(boxes.len(), 1);
        assert!(boxes[0].width >= 58.0);
        assert!(boxes[0].height >= 34.0);
    }
}
