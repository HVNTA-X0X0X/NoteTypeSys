use fusion_ocr_core::{ImageBuffer, Quad, Rect, Result};

/// A segmented text line candidate with its enclosing rectangle and oriented quad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineBox {
    pub rect: Rect,
    pub quad: Quad,
    pub ink_ratio: f32,
}

impl LineBox {
    pub fn from_rect(rect: Rect, ink_ratio: f32) -> Self {
        Self {
            rect,
            quad: Quad::from_rect(rect),
            ink_ratio,
        }
    }
}

fn count_ink_in_rect(bin_gray: &ImageBuffer, x0: u32, y0: u32, x1: u32, y1: u32) -> usize {
    let mut ink = 0usize;
    for y in y0..y1 {
        let row = bin_gray.row(y);
        for x in x0..x1 {
            if row[x as usize] < 128 {
                ink += 1;
            }
        }
    }
    ink
}

/// Recursive XY-cut block segmentation (handles multi-column notetaking layouts).
pub fn xy_cut_blocks(bin_gray: &ImageBuffer, min_gap_px: u32, max_depth: u32) -> Vec<Rect> {
    let mut out = Vec::new();
    xy_cut_recurse(
        bin_gray,
        0,
        0,
        bin_gray.width,
        bin_gray.height,
        min_gap_px.max(4),
        max_depth,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn xy_cut_recurse(
    img: &ImageBuffer,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    min_gap: u32,
    depth: u32,
    out: &mut Vec<Rect>,
) {
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    if w < 8 || h < 8 {
        return;
    }
    if count_ink_in_rect(img, x0, y0, x1, y1) == 0 {
        return;
    }
    if depth == 0 {
        out.push(Rect::new(x0 as f32, y0 as f32, w as f32, h as f32));
        return;
    }

    // Try vertical gutter split first (multi-column pages).
    let mut col_has_ink = vec![false; w as usize];
    for y in y0..y1 {
        let row = img.row(y);
        for x in x0..x1 {
            if row[x as usize] < 128 {
                col_has_ink[(x - x0) as usize] = true;
            }
        }
    }
    if let Some((gs, ge)) = find_largest_interior_gap(&col_has_ink, min_gap as usize) {
        let mid = x0 + ((gs + ge) / 2) as u32;
        if mid > x0 + 4 && mid + 4 < x1 {
            xy_cut_recurse(img, x0, y0, mid, y1, min_gap, depth - 1, out);
            xy_cut_recurse(img, mid, y0, x1, y1, min_gap, depth - 1, out);
            return;
        }
    }

    // Then try horizontal whitespace split.
    let mut row_has_ink = vec![false; h as usize];
    for y in y0..y1 {
        let row = img.row(y);
        for x in x0..x1 {
            if row[x as usize] < 128 {
                row_has_ink[(y - y0) as usize] = true;
                break;
            }
        }
    }
    if let Some((gs, ge)) = find_largest_interior_gap(&row_has_ink, (min_gap / 2).max(4) as usize) {
        let mid = y0 + ((gs + ge) / 2) as u32;
        if mid > y0 + 4 && mid + 4 < y1 {
            xy_cut_recurse(img, x0, y0, x1, mid, min_gap, depth - 1, out);
            xy_cut_recurse(img, x0, mid, x1, y1, min_gap, depth - 1, out);
            return;
        }
    }

    out.push(Rect::new(x0 as f32, y0 as f32, w as f32, h as f32));
}

fn find_largest_interior_gap(occupied: &[bool], min_gap: usize) -> Option<(usize, usize)> {
    let first = occupied.iter().position(|&b| b)?;
    let last = occupied.iter().rposition(|&b| b)?;
    let mut best: Option<(usize, usize)> = None;
    let mut i = first;
    while i <= last {
        if !occupied[i] {
            let start = i;
            while i <= last && !occupied[i] {
                i += 1;
            }
            let len = i - start;
            if len >= min_gap && best.is_none_or(|(bs, be)| len > (be - bs)) {
                best = Some((start, i));
            }
        } else {
            i += 1;
        }
    }
    best
}

/// Segment text lines inside a binarized page using horizontal projection profiles.
pub fn segment_lines_projection(bin_gray: &ImageBuffer, min_line_height: u32) -> Vec<LineBox> {
    let blocks = xy_cut_blocks(bin_gray, 28, 3);
    let mut lines = Vec::new();
    for b in blocks {
        let x0 = (b.x.floor() as u32).min(bin_gray.width);
        let y0 = (b.y.floor() as u32).min(bin_gray.height);
        let x1 = (b.right().ceil() as u32).min(bin_gray.width);
        let y1 = (b.bottom().ceil() as u32).min(bin_gray.height);

        let mut in_line = false;
        let mut line_start = y0;
        for y in y0..=y1 {
            let has_ink = if y < y1 {
                let row = bin_gray.row(y);
                (x0..x1).any(|x| row[x as usize] < 128)
            } else {
                false
            };
            if has_ink && !in_line {
                in_line = true;
                line_start = y;
            } else if !has_ink && in_line {
                in_line = false;
                let lh = y.saturating_sub(line_start);
                if lh >= min_line_height.max(3) {
                    // Tighten horizontal bounds to ink extents.
                    let mut min_x = x1;
                    let mut max_x = x0;
                    let mut ink_count = 0usize;
                    for ly in line_start..y {
                        let row = bin_gray.row(ly);
                        for lx in x0..x1 {
                            if row[lx as usize] < 128 {
                                min_x = min_x.min(lx);
                                max_x = max_x.max(lx + 1);
                                ink_count += 1;
                            }
                        }
                    }
                    if max_x > min_x {
                        let lw = max_x - min_x;
                        let ratio = ink_count as f32 / (lw * lh).max(1) as f32;
                        lines.push(LineBox::from_rect(
                            Rect::new(min_x as f32, line_start as f32, lw as f32, lh as f32),
                            ratio,
                        ));
                    }
                }
            }
        }
    }
    sort_reading_order(&mut lines);
    lines
}

/// Sort lines into natural top-to-bottom, left-to-right reading order
/// tolerant of slight baseline jitter.
pub fn sort_reading_order(lines: &mut [LineBox]) {
    // "On the same row" is not transitive, so it cannot be part of the comparison: the standard
    // sort panics on inconsistent orders. Find the rows first.
    lines.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
    let mut start = 0;
    for i in 1..=lines.len() {
        let row_ends = i == lines.len() || {
            let (first, next) = (&lines[start].rect, &lines[i].rect);
            next.y - first.y >= first.height.min(next.height) * 0.5
        };
        if row_ends {
            lines[start..i].sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
            start = i;
        }
    }
}

/// Split a binarized line crop into word horizontal spans `[x_start, x_end)` based on ink gaps.
pub fn split_word_spans(line_gray: &ImageBuffer, min_gap_px: u32) -> Vec<(u32, u32)> {
    let w = line_gray.width;
    let h = line_gray.height;
    let mut col_ink = vec![false; w as usize];
    for y in 0..h {
        let row = line_gray.row(y);
        for x in 0..w {
            if row[x as usize] < 128 {
                col_ink[x as usize] = true;
            }
        }
    }
    let mut spans = Vec::new();
    let mut x = 0u32;
    let gap = min_gap_px.max(2);
    while x < w {
        while x < w && !col_ink[x as usize] {
            x += 1;
        }
        if x >= w {
            break;
        }
        let start = x;
        let mut last_ink = x;
        let mut empty_run = 0u32;
        while x < w {
            if col_ink[x as usize] {
                last_ink = x;
                empty_run = 0;
            } else {
                empty_run += 1;
                if empty_run >= gap {
                    break;
                }
            }
            x += 1;
        }
        spans.push((start, last_ink + 1));
    }
    spans
}

/// Crop a `LineBox` with small safety padding clamped to image bounds.
pub fn crop_line(img: &ImageBuffer, line: &LineBox, pad_px: u32) -> Result<ImageBuffer> {
    let x0 = (line.rect.x.floor() as u32).saturating_sub(pad_px);
    let y0 = (line.rect.y.floor() as u32).saturating_sub(pad_px);
    let x1 = (line.rect.right().ceil() as u32 + pad_px).min(img.width);
    let y1 = (line.rect.bottom().ceil() as u32 + pad_px).min(img.height);
    img.crop(
        x0,
        y0,
        x1.saturating_sub(x0).max(1),
        y1.saturating_sub(y0).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    #[test]
    fn staggered_boxes_can_be_sorted() {
        // Each box shares a row with its neighbours but not with the ones after them.
        let mut lines: Vec<LineBox> = (0..60)
            .map(|i| {
                let (x, y) = ((i * 37 % 60) as f32 * 10.0, i as f32 * 4.0);
                LineBox::from_rect(Rect::new(x, y, 9.0, 12.0), 1.0)
            })
            .collect();
        lines.reverse();
        sort_reading_order(&mut lines);
        assert!(lines.len() == 60 && lines[0].rect.y < 6.0 && lines[59].rect.y > 220.0);
    }

    #[test]
    fn segments_two_lines_and_word_spans() {
        let w = 120u32;
        let h = 60u32;
        let mut data = vec![255u8; (w * h) as usize];
        // Line 1: two words separated by 12px gap
        for y in 10..20 {
            for x in 10..40 {
                data[(y * w + x) as usize] = 0;
            }
            for x in 52..90 {
                data[(y * w + x) as usize] = 0;
            }
        }
        // Line 2
        for y in 36..48 {
            for x in 12..100 {
                data[(y * w + x) as usize] = 0;
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let lines = segment_lines_projection(&img, 4);
        assert_eq!(lines.len(), 2);
        let c1 = crop_line(&img, &lines[0], 0).unwrap();
        let words = split_word_spans(&c1, 6);
        assert_eq!(words.len(), 2);
    }
}
