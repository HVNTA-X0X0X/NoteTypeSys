use fusion_ocr_core::{Affine, ImageBuffer, PixelFormat, Point2D, Result};

/// Estimate page skew angle in degrees over `[-max_abs_deg, +max_abs_deg]`
/// by maximizing horizontal projection-profile variance (coarse-to-fine search).
///
/// Expects a `Gray8` binarized image where dark pixels (`< 128`) are ink.
pub fn estimate_text_angle(bin_gray: &ImageBuffer, max_abs_deg: f32) -> f32 {
    let max_abs = max_abs_deg.clamp(1.0, 25.0);
    // Subsample large pages for sub-10ms deskew estimation.
    let step = ((bin_gray.width.max(bin_gray.height) / 360).max(1)) as usize;
    let mut ink_points: Vec<(f32, f32)> = Vec::new();
    let cx = bin_gray.width as f32 * 0.5;
    let cy = bin_gray.height as f32 * 0.5;

    let mut y = 0usize;
    while y < bin_gray.height as usize {
        let row = bin_gray.row(y as u32);
        let mut x = 0usize;
        while x < bin_gray.width as usize {
            if row[x] < 128 {
                ink_points.push((x as f32 - cx, y as f32 - cy));
            }
            x += step;
        }
        y += step;
    }

    if ink_points.len() < 16 {
        return 0.0;
    }

    let bins = ((bin_gray.height as usize) / step).max(16) + 8;
    let half_bins = (bins as f32) * 0.5;
    let inv_step = 1.0 / step as f32;

    let score = |deg: f32| -> f64 {
        let rad = deg.to_radians();
        let sin_a = rad.sin();
        let cos_a = rad.cos();
        let mut hist = vec![0u32; bins];
        for &(dx, dy) in &ink_points {
            let ry = (-dx * sin_a + dy * cos_a) * inv_step + half_bins;
            let bi = ry.round() as isize;
            if bi >= 0 && (bi as usize) < bins {
                hist[bi as usize] += 1;
            }
        }
        let n = hist.len() as f64;
        let mean = ink_points.len() as f64 / n;
        hist.iter()
            .map(|&v| {
                let d = v as f64 - mean;
                d * d
            })
            .sum::<f64>()
            / n
    };

    // Coarse sweep at 1.0 deg step.
    let mut best_angle = 0.0f32;
    let mut best_score = score(0.0);
    let mut a = -max_abs;
    while a <= max_abs + 1e-4 {
        let s = score(a);
        if s > best_score {
            best_score = s;
            best_angle = a;
        }
        a += 1.0;
    }

    // Fine sweep around coarse winner at 0.25 deg step.
    let lo = (best_angle - 1.0).max(-max_abs);
    let hi = (best_angle + 1.0).min(max_abs);
    let mut f = lo;
    while f <= hi + 1e-4 {
        let s = score(f);
        if s > best_score {
            best_score = s;
            best_angle = f;
        }
        f += 0.25;
    }

    if best_angle.abs() < 0.25 {
        0.0
    } else {
        best_angle
    }
}

/// Rotate a `Gray8` image around its center by `angle_deg` using bilinear sampling.
pub fn rotate_gray(gray: &ImageBuffer, angle_deg: f32, fill: u8) -> Result<ImageBuffer> {
    if angle_deg.abs() < 0.05 {
        return Ok(gray.clone());
    }
    let w = gray.width as usize;
    let h = gray.height as usize;
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let rad = (-angle_deg).to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let mut out = vec![fill; w * h];
    for y in 0..h {
        let dy = y as f32 - cy;
        for x in 0..w {
            let dx = x as f32 - cx;
            let sx = dx * cos_a - dy * sin_a + cx;
            let sy = dx * sin_a + dy * cos_a + cy;
            if sx < 0.0 || sy < 0.0 || sx >= (w - 1) as f32 || sy >= (h - 1) as f32 {
                continue;
            }
            let x0 = sx.floor() as usize;
            let y0 = sy.floor() as usize;
            let wx = sx - x0 as f32;
            let wy = sy - y0 as f32;
            let r0 = gray.row(y0 as u32);
            let r1 = gray.row((y0 + 1) as u32);
            let v00 = r0[x0] as f32;
            let v10 = r0[x0 + 1] as f32;
            let v01 = r1[x0] as f32;
            let v11 = r1[x0 + 1] as f32;
            let top = v00 + (v10 - v00) * wx;
            let bot = v01 + (v11 - v01) * wx;
            out[y * w + x] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
        }
    }
    ImageBuffer::new(gray.width, gray.height, PixelFormat::Gray8, out)
}

/// Rotate any supported `ImageBuffer` (`Gray8`/`Rgb8`/`Rgba8`/`Bgra8`) around its center
/// using bilinear interpolation so neural OCR models receive crisp anti-aliased pixels.
pub fn rotate_image(img: &ImageBuffer, angle_deg: f32, fill: u8) -> Result<ImageBuffer> {
    if angle_deg.abs() < 0.05 {
        return Ok(img.clone());
    }
    if img.format == PixelFormat::Gray8 {
        return rotate_gray(img, angle_deg, fill);
    }
    let w = img.width as usize;
    let h = img.height as usize;
    let bpp = img.format.bytes_per_pixel();
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let rad = (-angle_deg).to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let mut out = vec![fill; w * h * bpp];
    for y in 0..h {
        let dy = y as f32 - cy;
        for x in 0..w {
            let dx = x as f32 - cx;
            let sx = dx * cos_a - dy * sin_a + cx;
            let sy = dx * sin_a + dy * cos_a + cy;
            if sx < 0.0 || sy < 0.0 || sx >= (w - 1) as f32 || sy >= (h - 1) as f32 {
                continue;
            }
            let x0 = sx.floor() as usize;
            let y0 = sy.floor() as usize;
            let wx = sx - x0 as f32;
            let wy = sy - y0 as f32;
            let r0 = img.row(y0 as u32);
            let r1 = img.row((y0 + 1) as u32);
            let dst = (y * w + x) * bpp;
            for c in 0..bpp {
                let v00 = r0[x0 * bpp + c] as f32;
                let v10 = r0[(x0 + 1) * bpp + c] as f32;
                let v01 = r1[x0 * bpp + c] as f32;
                let v11 = r1[(x0 + 1) * bpp + c] as f32;
                let top = v00 + (v10 - v00) * wx;
                let bot = v01 + (v11 - v01) * wx;
                out[dst + c] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    ImageBuffer::new(img.width, img.height, img.format, out)
}

/// Typical colour of the image border, used to fill areas uncovered by rotation.
fn border_colour(img: &ImageBuffer) -> [u8; 4] {
    let bpp = img.format.bytes_per_pixel();
    let mut out = [255u8; 4];
    for (c, slot) in out.iter_mut().enumerate().take(bpp) {
        let mut v: Vec<u8> = Vec::new();
        for y in [0, img.height - 1] {
            v.extend(img.row(y).iter().skip(c).step_by(bpp));
        }
        for y in 0..img.height {
            let r = img.row(y);
            v.push(r[c]);
            v.push(r[r.len() - bpp + c]);
        }
        let mid = v.len() / 2;
        *slot = *v.select_nth_unstable(mid).1;
    }
    out
}

/// Rotate like [`rotate_image`] but grow the canvas so no corner is cut off. Also returns the map
/// from output pixels back to input pixels.
pub fn rotate_expand(img: &ImageBuffer, angle_deg: f32) -> Result<(ImageBuffer, Affine)> {
    if angle_deg.abs() < 0.05 {
        return Ok((img.clone(), Affine::IDENTITY));
    }
    let (sin, cos) = (-angle_deg).to_radians().sin_cos();
    let (w, h) = (img.width as f32, img.height as f32);
    let ow = (w * cos.abs() + h * sin.abs()).ceil() as usize;
    let oh = (w * sin.abs() + h * cos.abs()).ceil() as usize;
    let (cx, cy) = ((w - 1.0) * 0.5, (h - 1.0) * 0.5);
    let (ox, oy) = ((ow as f32 - 1.0) * 0.5, (oh as f32 - 1.0) * 0.5);
    let back = Affine {
        a: cos,
        b: -sin,
        c: cx - ox * cos + oy * sin,
        d: sin,
        e: cos,
        f: cy - ox * sin - oy * cos,
    };
    let bpp = img.format.bytes_per_pixel();
    let fill = border_colour(img);
    let mut out = Vec::with_capacity(ow * oh * bpp);
    for _ in 0..ow * oh {
        out.extend_from_slice(&fill[..bpp]);
    }
    for y in 0..oh {
        for x in 0..ow {
            let p = back.apply(Point2D::new(x as f32, y as f32));
            if p.x < 0.0 || p.y < 0.0 || p.x > w - 1.0 || p.y > h - 1.0 {
                continue;
            }
            let (x0, y0) = (p.x as usize, p.y as usize);
            let (x1, y1) = (
                (x0 + 1).min(img.width as usize - 1),
                (y0 + 1).min(img.height as usize - 1),
            );
            let (wx, wy) = (p.x - x0 as f32, p.y - y0 as f32);
            let (r0, r1) = (img.row(y0 as u32), img.row(y1 as u32));
            for c in 0..bpp {
                let top = r0[x0 * bpp + c] as f32 * (1.0 - wx) + r0[x1 * bpp + c] as f32 * wx;
                let bot = r1[x0 * bpp + c] as f32 * (1.0 - wx) + r1[x1 * bpp + c] as f32 * wx;
                out[(y * ow + x) * bpp + c] = (top + (bot - top) * wy).round() as u8;
            }
        }
    }
    Ok((
        ImageBuffer::new(ow as u32, oh as u32, img.format, out)?,
        back,
    ))
}

/// Rotate clockwise by `turns` quarter turns, with the map from output back to input pixels.
pub fn rotate_quarter(img: &ImageBuffer, turns: u32) -> Result<(ImageBuffer, Affine)> {
    let (w, h) = (img.width as usize, img.height as usize);
    let (wf, hf) = (w as f32 - 1.0, h as f32 - 1.0);
    let (ow, oh, back) = match turns % 4 {
        0 => return Ok((img.clone(), Affine::IDENTITY)),
        1 => (
            h,
            w,
            Affine {
                a: 0.0,
                b: 1.0,
                c: 0.0,
                d: -1.0,
                e: 0.0,
                f: hf,
            },
        ),
        2 => (
            w,
            h,
            Affine {
                a: -1.0,
                b: 0.0,
                c: wf,
                d: 0.0,
                e: -1.0,
                f: hf,
            },
        ),
        _ => (
            h,
            w,
            Affine {
                a: 0.0,
                b: -1.0,
                c: wf,
                d: 1.0,
                e: 0.0,
                f: 0.0,
            },
        ),
    };
    let bpp = img.format.bytes_per_pixel();
    let mut out = vec![0u8; ow * oh * bpp];
    for y in 0..oh {
        for x in 0..ow {
            let p = back.apply(Point2D::new(x as f32, y as f32));
            let src = &img.row(p.y as u32)[p.x as usize * bpp..][..bpp];
            out[(y * ow + x) * bpp..][..bpp].copy_from_slice(src);
        }
    }
    Ok((
        ImageBuffer::new(ow as u32, oh as u32, img.format, out)?,
        back,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotations_map_pixels_back() {
        let mut data = vec![250u8; 60 * 40];
        data[7 * 60 + 50] = 0;
        let img = ImageBuffer::new(60, 40, PixelFormat::Gray8, data).unwrap();
        let darkest = |i: &ImageBuffer| {
            let k = (0..i.data.len()).min_by_key(|&k| i.data[k]).unwrap();
            Point2D::new((k % i.width as usize) as f32, (k / i.width as usize) as f32)
        };
        for turns in 0..4 {
            let (r, back) = rotate_quarter(&img, turns).unwrap();
            assert_eq!(
                back.apply(darkest(&r)),
                Point2D::new(50.0, 7.0),
                "turns={turns}"
            );
        }
        let (r, back) = rotate_expand(&img, 12.0).unwrap();
        let p = back.apply(darkest(&r));
        assert!((p.x - 50.0).abs() < 1.0 && (p.y - 7.0).abs() < 1.0, "{p:?}");
        assert_eq!(r.data[0], 250, "corners take the paper colour");
    }

    #[test]
    fn recovers_skew_angle() {
        let w = 240u32;
        let h = 120u32;
        let mut data = vec![255u8; (w * h) as usize];
        for row_base in [25u32, 55, 85] {
            for x in 20..220 {
                for dy in 0..4 {
                    let y = row_base + dy;
                    data[(y * w + x) as usize] = 0;
                }
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let skewed = rotate_gray(&img, 6.0, 255).unwrap();
        let est = estimate_text_angle(&skewed, 15.0);
        assert!(
            (est - 6.0).abs() <= 1.5,
            "expected ~6.0 deg skew, got {est}"
        );
    }
}
