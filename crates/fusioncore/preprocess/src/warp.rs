use fusion_ocr_core::{ImageBuffer, Quad, Result};

/// Bilinearly warp an arbitrary 4-point oriented `Quad` into an upright `out_w x out_h` image.
/// Used for tilted handwritten/photographed notebook lines before recognition.
pub fn warp_quad(img: &ImageBuffer, quad: Quad, out_w: u32, out_h: u32) -> Result<ImageBuffer> {
    let w = out_w.max(1);
    let h = out_h.max(1);
    let bpp = img.format.bytes_per_pixel();
    let mut out = vec![0u8; w as usize * h as usize * bpp];

    let max_x = (img.width - 1) as f32;
    let max_y = (img.height - 1) as f32;
    let inv_wm1 = if w > 1 { 1.0 / (w - 1) as f32 } else { 0.0 };
    let inv_hm1 = if h > 1 { 1.0 / (h - 1) as f32 } else { 0.0 };

    for dy in 0..h {
        let v = dy as f32 * inv_hm1;
        let lx = quad.top_left.x + (quad.bottom_left.x - quad.top_left.x) * v;
        let ly = quad.top_left.y + (quad.bottom_left.y - quad.top_left.y) * v;
        let rx = quad.top_right.x + (quad.bottom_right.x - quad.top_right.x) * v;
        let ry = quad.top_right.y + (quad.bottom_right.y - quad.top_right.y) * v;

        for dx in 0..w {
            let u = dx as f32 * inv_wm1;
            let sx = (lx + (rx - lx) * u).clamp(0.0, max_x);
            let sy = (ly + (ry - ly) * u).clamp(0.0, max_y);

            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let x1 = (x0 + 1).min(img.width - 1);
            let y1 = (y0 + 1).min(img.height - 1);
            let wx = sx - x0 as f32;
            let wy = sy - y0 as f32;

            let r0 = img.row(y0);
            let r1 = img.row(y1);
            let dst = (dy as usize * w as usize + dx as usize) * bpp;

            for c in 0..bpp {
                let v00 = r0[x0 as usize * bpp + c] as f32;
                let v10 = r0[x1 as usize * bpp + c] as f32;
                let v01 = r1[x0 as usize * bpp + c] as f32;
                let v11 = r1[x1 as usize * bpp + c] as f32;
                let top = v00 + (v10 - v00) * wx;
                let bot = v01 + (v11 - v01) * wx;
                out[dst + c] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    ImageBuffer::new(w, h, img.format, out)
}

/// Content hash over every pixel, for incremental line caching.
///
/// A sparse grid is not enough: two lines that differ in one digit would share a hash and the
/// second would silently get the first one's text.
pub fn compute_crop_hash(crop: &ImageBuffer) -> u64 {
    const PRIME: u64 = 0x100000001b3;
    let mut h = 0xcbf29ce484222325u64;
    let mut mix = |v: u64| {
        h = (h ^ v).wrapping_mul(PRIME);
        h ^= h >> 29;
    };
    mix((crop.width as u64) << 32 | crop.height as u64);
    for y in 0..crop.height {
        for chunk in crop.row(y).chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            mix(u64::from_le_bytes(b));
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::{PixelFormat, Point2D, Rect};

    #[test]
    fn warp_identity_and_rotated_quad() {
        let mut data = vec![255u8; 40 * 20];
        for y in 5..15 {
            for x in 10..30 {
                data[y * 40 + x] = 0;
            }
        }
        let img = ImageBuffer::new(40, 20, PixelFormat::Gray8, data).unwrap();
        let rect = Rect::new(10.0, 5.0, 19.0, 9.0);
        let warped = warp_quad(&img, Quad::from_rect(rect), 20, 10).unwrap();
        assert_eq!(warped.row(5)[10], 0);

        // 90-degree rotated quad mapping preserves interior dark ink.
        let rot_quad = Quad::new(
            Point2D::new(29.0, 5.0),
            Point2D::new(29.0, 14.0),
            Point2D::new(10.0, 14.0),
            Point2D::new(10.0, 5.0),
        );
        let warped_rot = warp_quad(&img, rot_quad, 10, 20).unwrap();
        assert_eq!(warped_rot.row(10)[5], 0);
    }

    #[test]
    fn crop_hash_distinguishes_content() {
        let a = ImageBuffer::new(32, 16, PixelFormat::Gray8, vec![240u8; 512]).unwrap();
        let mut b_data = vec![240u8; 512];
        for y in 4..12 {
            for x in 8..24 {
                b_data[y * 32 + x] = 10;
            }
        }
        let b = ImageBuffer::new(32, 16, PixelFormat::Gray8, b_data).unwrap();
        assert_eq!(compute_crop_hash(&a), compute_crop_hash(&a));
        assert_ne!(compute_crop_hash(&a), compute_crop_hash(&b));
        // A change of a few pixels (say 3 -> 8 in a long line) must be noticed.
        let mut c = a.clone();
        c.data[5 * 32 + 11] = 0;
        assert_ne!(compute_crop_hash(&a), compute_crop_hash(&c));
    }
}
