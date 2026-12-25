use fusion_ocr_core::{ImageBuffer, PixelFormat, Result};

/// Convert any supported `ImageBuffer` into a tight `Gray8` buffer.
pub fn to_grayscale(img: &ImageBuffer) -> Result<ImageBuffer> {
    if img.format == PixelFormat::Gray8 && img.stride == img.width as usize {
        return Ok(img.clone());
    }
    let w = img.width as usize;
    let h = img.height as usize;
    let mut out = vec![0u8; w * h];
    for y in 0..img.height {
        let row_off = y as usize * w;
        for x in 0..img.width {
            out[row_off + x as usize] = img.luma_at(x, y);
        }
    }
    ImageBuffer::new(img.width, img.height, PixelFormat::Gray8, out)
}

/// Compute global Otsu threshold minimizing intra-class variance.
pub fn otsu_threshold(gray: &ImageBuffer) -> u8 {
    let mut hist = [0u64; 256];
    let total = (gray.width as u64) * (gray.height as u64);
    if total == 0 {
        return 128;
    }
    for y in 0..gray.height {
        let row = gray.row(y);
        for &p in row {
            hist[p as usize] += 1;
        }
    }

    let mut sum_all = 0.0f64;
    for (i, &c) in hist.iter().enumerate() {
        sum_all += i as f64 * c as f64;
    }

    let mut sum_b = 0.0f64;
    let mut w_b = 0u64;
    let mut max_var = -1.0f64;
    let mut best_start = 128u8;
    let mut best_end = 128u8;

    for (t, &c) in hist.iter().enumerate() {
        w_b += c;
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as f64 * c as f64;
        let m_b = sum_b / w_b as f64;
        let m_f = (sum_all - sum_b) / w_f as f64;
        let diff = m_b - m_f;
        let var = w_b as f64 * w_f as f64 * diff * diff;
        if var > max_var + 1e-9 {
            max_var = var;
            best_start = t as u8;
            best_end = t as u8;
        } else if (var - max_var).abs() <= 1e-9 {
            best_end = t as u8;
        }
    }
    ((best_start as u16 + best_end as u16) / 2) as u8
}

/// Fast integral-image Sauvola adaptive binarization (Tesseract-inspired)
/// for unevenly lit / shadowed photographed notebook pages.
///
/// Output: `Gray8` where foreground ink is `0` and background paper is `255`.
pub fn sauvola_binarize(gray: &ImageBuffer, window: u32, k: f32) -> Result<ImageBuffer> {
    let w = gray.width as usize;
    let h = gray.height as usize;
    let iw = w + 1;
    let mut integral = vec![0f64; iw * (h + 1)];
    let mut integral_sq = vec![0f64; iw * (h + 1)];

    for y in 0..h {
        let row = gray.row(y as u32);
        let mut row_sum = 0f64;
        let mut row_sq = 0f64;
        for x in 0..w {
            let v = row[x] as f64;
            row_sum += v;
            row_sq += v * v;
            let idx = (y + 1) * iw + (x + 1);
            integral[idx] = integral[y * iw + (x + 1)] + row_sum;
            integral_sq[idx] = integral_sq[y * iw + (x + 1)] + row_sq;
        }
    }

    let half = (window.max(3) / 2) as usize;
    let mut out = vec![255u8; w * h];
    let r = 128.0f64;
    let k = k as f64;

    for y in 0..h {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        let row = gray.row(y as u32);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let count = ((x1 - x0) * (y1 - y0)) as f64;

            let sum = integral[y1 * iw + x1] - integral[y0 * iw + x1] - integral[y1 * iw + x0]
                + integral[y0 * iw + x0];
            let sq =
                integral_sq[y1 * iw + x1] - integral_sq[y0 * iw + x1] - integral_sq[y1 * iw + x0]
                    + integral_sq[y0 * iw + x0];

            let mean = sum / count;
            let var = (sq / count - mean * mean).max(0.0);
            let stddev = var.sqrt();
            let thresh = mean * (1.0 + k * (stddev / r - 1.0));
            out[y * w + x] = if (row[x] as f64) <= thresh { 0 } else { 255 };
        }
    }

    ImageBuffer::new(gray.width, gray.height, PixelFormat::Gray8, out)
}

/// Grayscale with dark ink on light paper: inverts dark-mode pages and blackboards.
pub fn to_dark_on_light(img: &ImageBuffer) -> Result<ImageBuffer> {
    let mut gray = to_grayscale(img)?;
    let mut hist = [0usize; 256];
    for y in 0..gray.height {
        gray.row(y).iter().for_each(|&v| hist[v as usize] += 1);
    }
    // Paper covers most of a page, so the median pixel is paper.
    let half = gray.width as usize * gray.height as usize / 2;
    let mut seen = 0;
    let median = hist.iter().position(|n| {
        seen += n;
        seen > half
    });
    // Text on dark paper is much brighter than it; a merely shaded page has nothing that bright.
    let brightest = hist.iter().rposition(|&n| n > 0).unwrap_or(255);
    if let Some(m) = median.filter(|&m| m < 110 && brightest > m + 80) {
        let darker: usize = hist[..m.saturating_sub(40)].iter().sum();
        let brighter: usize = hist[(m + 40).min(255)..].iter().sum();
        if brighter > darker {
            gray.data.iter_mut().for_each(|v| *v = 255 - *v);
        }
    }
    Ok(gray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otsu_separates_bimodal_image() {
        let mut data = vec![235u8; 64 * 32];
        for y in 8..24 {
            for x in 10..54 {
                data[y * 64 + x] = 25;
            }
        }
        let img = ImageBuffer::new(64, 32, PixelFormat::Gray8, data).unwrap();
        let t = otsu_threshold(&img);
        assert!(t > 25 && t < 235, "unexpected threshold {t}");
    }

    #[test]
    fn sauvola_handles_lighting_gradient() {
        let w = 80u32;
        let h = 40u32;
        let mut data = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let bg = (120.0 + 120.0 * (x as f32 / w as f32)) as u8;
                data[(y * w + x) as usize] = bg;
            }
        }
        // Dark ink bar spanning both dark-left and bright-right paper regions.
        for y in 16..22 {
            for x in 10..70 {
                let idx = (y * w + x) as usize;
                data[idx] = data[idx].saturating_sub(90);
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let bin = sauvola_binarize(&img, 15, 0.25).unwrap();
        assert_eq!(bin.row(18)[15], 0);
        assert_eq!(bin.row(18)[65], 0);
        assert_eq!(bin.row(4)[15], 255);
        assert_eq!(bin.row(4)[65], 255);
    }

    #[test]
    fn inverts_only_light_on_dark() {
        let page = |paper: u8, ink: u8| {
            let mut d = vec![paper; 40 * 40];
            d[400..460].fill(ink);
            to_dark_on_light(&ImageBuffer::new(40, 40, PixelFormat::Gray8, d).unwrap()).unwrap()
        };
        assert_eq!((page(30, 220).data[0], page(30, 220).data[410]), (225, 35));
        assert_eq!(page(240, 20).data[0], 240);
        assert_eq!(
            page(100, 10).data[0],
            100,
            "a shadowed page keeps its polarity"
        );
    }
}
