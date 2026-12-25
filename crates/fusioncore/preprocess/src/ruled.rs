//! Removal of printed notebook ruling (lines and square grids).
use fusion_ocr_core::{ImageBuffer, Result};

/// Longest thickness, in pixels, of a printed ruling line.
const MAX_THICKNESS: usize = 5;

#[derive(Debug, Clone, Copy)]
struct Band {
    start: usize,
    end: usize,
}

/// A page with its notebook ruling erased.
pub struct CleanedPaper {
    pub image: ImageBuffer,
    /// Vertical lines were evenly spaced as well, as on squared paper.
    pub is_grid: bool,
}

/// Erase notebook ruling, or return `None` when the page is not ruled paper.
///
/// Ruling is told apart from table borders by being evenly spaced, repeated many times, running
/// off the page edge, and lighter than the writing.
pub fn strip_ruled_paper(img: &ImageBuffer) -> Result<Option<CleanedPaper>> {
    let (w, h) = (img.width as usize, img.height as usize);
    if w < 80 || h < 80 {
        return Ok(None);
    }
    let luma: Vec<u8> = (0..w * h)
        .map(|i| img.luma_at((i % w) as u32, (i / w) as u32))
        .collect();
    let rows = ruling(w, h, |along, across| luma[across * w + along]);
    let cols = ruling(h, w, |along, across| luma[along * w + across]);
    // Vertical lines alone are column separators or a lone margin, not ruled paper.
    if rows.is_empty() {
        return Ok(None);
    }
    let mut out = img.clone();
    erase(&mut out, &luma, &rows, w, true);
    // Horizontal lines are already gone from `out`; judge ink for columns on the cleaned page.
    let cleaned: Vec<u8> = (0..w * h)
        .map(|i| out.luma_at((i % w) as u32, (i / w) as u32))
        .collect();
    let is_grid = !cols.is_empty();
    let mut cols = cols;
    if !is_grid {
        cols = margin_lines(w, h, &cleaned);
    }
    erase(&mut out, &cleaned, &cols, w, false);
    Ok(Some(CleanedPaper {
        image: out,
        is_grid,
    }))
}

/// Contrast of a pixel against the paper just outside a thin line at the same place.
fn line_contrast(at: &impl Fn(usize, usize) -> u8, along: usize, across: usize, n: usize) -> i32 {
    let before = at(along, across.saturating_sub(MAX_THICKNESS));
    let after = at(along, (across + MAX_THICKNESS).min(n - 1));
    before.min(after) as i32 - at(along, across) as i32
}

fn line_bands(len: usize, n: usize, at: &impl Fn(usize, usize) -> u8) -> Vec<Band> {
    let step = (len / 400).max(1);
    let samples = len.div_ceil(step);
    let is_line = |across: usize| {
        let mut hits = 0usize;
        let (mut first, mut last) = (usize::MAX, 0usize);
        for along in (0..len).step_by(step) {
            if line_contrast(at, along, across, n) >= 8 {
                hits += 1;
                first = first.min(along);
                last = along;
            }
        }
        // Writing hides part of a line, but it still has to reach both page edges.
        hits * 100 >= samples * 60 && first <= len / 25 && last + len / 25 >= len - step
    };
    let mut bands: Vec<Band> = Vec::new();
    for a in 0..n {
        if is_line(a) {
            match bands.last_mut() {
                Some(b) if b.end == a => b.end = a + 1,
                _ => bands.push(Band {
                    start: a,
                    end: a + 1,
                }),
            }
        }
    }
    bands.retain(|b| b.end - b.start <= MAX_THICKNESS);
    bands
}

/// Evenly spaced lines paler than ink; empty when they do not form ruling.
fn ruling(len: usize, n: usize, at: impl Fn(usize, usize) -> u8) -> Vec<Band> {
    let bands = line_bands(len, n, &at);
    if bands.len() < 5 {
        return Vec::new();
    }
    let mut gaps: Vec<f32> = bands
        .windows(2)
        .map(|p| (p[1].start - p[0].start) as f32)
        .collect();
    let sorted = {
        let mut g = gaps.clone();
        g.sort_by(f32::total_cmp);
        g
    };
    let pitch = sorted[sorted.len() / 2];
    // A line hidden by writing leaves a gap of two or more whole pitches.
    gaps.retain(|g| {
        let k = (g / pitch).round().max(1.0);
        (g - k * pitch).abs() <= (0.12 * pitch).max(1.5)
    });
    if pitch < 6.0 || gaps.len() * 10 < sorted.len() * 8 {
        return Vec::new();
    }
    // Compare line tone with the darkest strokes on the page.
    let mut tones: Vec<u8> = bands
        .iter()
        .flat_map(|b| {
            (0..len)
                .step_by((len / 50).max(1))
                .map(|a| at(a, (b.start + b.end) / 2))
        })
        .collect();
    let mid = tones.len() / 2;
    let line_tone = *tones.select_nth_unstable(mid).1 as i32;
    let mut all: Vec<u8> = (0..n)
        .step_by(2)
        .flat_map(|x| (0..len).step_by(2).map(move |a| (a, x)))
        .map(|(a, x)| at(a, x))
        .collect();
    let k = all.len() / 1000; // Sparse pages may hold a single word.
    let ink = *all.select_nth_unstable(k).1 as i32;
    if line_tone < ink + 40 {
        return Vec::new();
    }
    bands
}

/// Full-height vertical margin rules, which accompany horizontal ruling.
fn margin_lines(w: usize, h: usize, luma: &[u8]) -> Vec<Band> {
    let bands = line_bands(h, w, &|along, across| luma[along * w + across]);
    if bands.len() <= 2 {
        bands
    } else {
        Vec::new()
    }
}

fn erase(out: &mut ImageBuffer, luma: &[u8], bands: &[Band], w: usize, horizontal: bool) {
    let h = luma.len() / w;
    let bpp = out.format.bytes_per_pixel();
    let (len, n) = if horizontal { (w, h) } else { (h, w) };
    let pos = |along: usize, across: usize| {
        if horizontal {
            (along, across)
        } else {
            (across, along)
        }
    };
    for b in bands {
        // Include the anti-aliased fringe.
        let lo = b.start.saturating_sub(1);
        let hi = (b.end + 1).min(n);
        let mut tones: Vec<u8> = (0..len)
            .map(|a| {
                let (x, y) = pos(a, (b.start + b.end) / 2);
                luma[y * w + x]
            })
            .collect();
        let mid = len / 2;
        let tone = *tones.select_nth_unstable(mid).1 as i32;
        for a in 0..len {
            let (bx, by) = pos(a, lo.saturating_sub(1));
            let (ax, ay) = pos(a, hi.min(n - 1));
            let (before, after) = (luma[by * w + bx] as i32, luma[ay * w + ax] as i32);
            // Ink on both sides means a stroke crosses here: continue it. Otherwise use paper.
            let crossing = before < tone - 20 && after < tone - 20;
            let (sx, sy) = if crossing == (before < after) {
                (bx, by)
            } else {
                (ax, ay)
            };
            for across in lo..hi {
                let (x, y) = pos(a, across);
                if (luma[y * w + x] as i32) < tone - 20 && !crossing {
                    continue; // Writing on top of the line.
                }
                let src = sy * out.stride + sx * bpp;
                let dst = y * out.stride + x * bpp;
                out.data.copy_within(src..src + bpp, dst);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    fn page(line: u8, inset: usize) -> ImageBuffer {
        let (w, h) = (300usize, 240usize);
        let mut d = vec![250u8; w * h];
        for y in (20..h).step_by(30) {
            for x in inset..w - inset {
                d[y * w + x] = line;
                d[(y + 1) * w + x] = line;
            }
        }
        // A pen stroke crossing one ruling line.
        for y in 40..70 {
            for x in 100..104 {
                d[y * w + x] = 20;
            }
        }
        ImageBuffer::new(w as u32, h as u32, PixelFormat::Gray8, d).unwrap()
    }

    #[test]
    fn removes_ruling_but_keeps_crossing_ink() {
        let out = strip_ruled_paper(&page(190, 0))
            .unwrap()
            .expect("ruled")
            .image;
        assert_eq!(out.row(20)[10], 250);
        assert_eq!(out.row(51)[200], 250);
        assert!((40..70).all(|y| out.row(y)[101] == 20));
    }

    #[test]
    fn leaves_tables_alone() {
        assert!(
            strip_ruled_paper(&page(190, 40)).unwrap().is_none(),
            "lines stop before the edge"
        );
        assert!(
            strip_ruled_paper(&page(20, 0)).unwrap().is_none(),
            "lines as dark as ink"
        );
    }
}
