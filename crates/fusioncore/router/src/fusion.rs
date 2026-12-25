use fusion_ocr_backends::Script;
use fusion_ocr_core::RecognizedLine;

/// Suppress duplicate overlapping lines keeping the highest confidence candidate.
pub fn nms_lines(mut lines: Vec<RecognizedLine>, iou_threshold: f32) -> Vec<RecognizedLine> {
    lines.sort_by(|a, b| b.avg_confidence().total_cmp(&a.avg_confidence()));
    let mut kept: Vec<RecognizedLine> = Vec::with_capacity(lines.len());
    for cand in lines {
        let overlaps = kept.iter().any(|k| k.quad.iou(&cand.quad) >= iou_threshold);
        if !overlaps {
            kept.push(cand);
        }
    }
    kept
}

/// Apply NMS and restore natural column-first reading order (recursive XY-cut
/// so two-column notes read left column completely before right column).
pub fn sort_and_merge_lines(lines: Vec<RecognizedLine>, iou_threshold: f32) -> Vec<RecognizedLine> {
    let kept = nms_lines(lines, iou_threshold);
    sort_xy_columns(kept)
}

fn sort_xy_columns(mut lines: Vec<RecognizedLine>) -> Vec<RecognizedLine> {
    if lines.len() <= 2 {
        sort_row_major(&mut lines);
        return lines;
    }

    if let Some(split_x) = find_gutter(&lines) {
        let (left, right): (Vec<_>, Vec<_>) =
            lines.into_iter().partition(|l| l.rect.center().x < split_x);
        // Arabic and Hebrew columns start on the right.
        let rtl = |v: &[RecognizedLine]| {
            v.iter()
                .filter(|l| Script::dominant(&l.text).is_some_and(Script::is_rtl))
                .count()
                * 2
                > v.len()
        };
        let (a, b) = if rtl(&left) && rtl(&right) {
            (right, left)
        } else {
            (left, right)
        };
        let mut out = sort_xy_columns(a);
        out.extend(sort_xy_columns(b));
        return out;
    }
    lines.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
    if let Some(k) = heading_above_columns(&lines) {
        let body = lines.split_off(k);
        let mut out = sort_xy_columns(lines);
        out.extend(sort_xy_columns(body));
        return out;
    }

    sort_row_major(&mut lines);
    lines
}

/// Top to bottom, then along the reading direction within a row.
fn sort_row_major(lines: &mut Vec<RecognizedLine>) {
    lines.sort_by(|a, b| a.rect.center().y.total_cmp(&b.rect.center().y));
    let mut rows: Vec<Vec<RecognizedLine>> = Vec::new();
    for l in lines.drain(..) {
        match rows.last_mut() {
            // Compare with the first line of the row so that a slope cannot chain rows together.
            Some(row) if same_row(&row[0], &l) => row.push(l),
            _ => rows.push(vec![l]),
        }
    }
    for mut row in rows {
        let rtl = row
            .iter()
            .filter(|l| Script::dominant(&l.text).is_some_and(Script::is_rtl))
            .count()
            * 2
            > row.len();
        row.sort_by(|a, b| {
            let o = a.rect.x.total_cmp(&b.rect.x);
            if rtl {
                o.reverse()
            } else {
                o
            }
        });
        lines.extend(row);
    }
}

fn same_row(a: &RecognizedLine, b: &RecognizedLine) -> bool {
    (a.rect.center().y - b.rect.center().y).abs() < a.rect.height.min(b.rect.height) * 0.5
}

/// Split a full-width heading off the top of a two-column block. Returns the number of leading
/// lines (in y order) that belong to the heading.
fn heading_above_columns(lines: &[RecognizedLine]) -> Option<usize> {
    for k in 1..lines.len().saturating_sub(5).min(6) {
        let body = &lines[k..];
        let head_bottom = lines[..k]
            .iter()
            .map(|l| l.rect.bottom())
            .fold(0.0, f32::max);
        if body.iter().any(|l| l.rect.center().y < head_bottom) {
            continue;
        }
        let Some(x) = find_gutter(body) else {
            continue;
        };
        // Columns of prose, not a table that must be read row by row.
        let prose = |left: bool| {
            let side = body.iter().filter(|l| (l.rect.center().x < x) == left);
            let words: Vec<usize> = side.map(|l| l.text.split_whitespace().count()).collect();
            words.len() >= 3 && words.iter().sum::<usize>() >= 3 * words.len()
        };
        if prose(true) && prose(false) {
            return Some(k);
        }
    }
    None
}

/// X position of the widest empty vertical band between lines.
fn find_gutter(lines: &[RecognizedLine]) -> Option<f32> {
    let mut xs: Vec<(f32, f32)> = lines.iter().map(|l| (l.rect.x, l.rect.right())).collect();
    xs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let min_x = xs.first()?.0;
    let max_x = xs.iter().map(|p| p.1).fold(min_x, f32::max);
    let min_gutter = ((max_x - min_x) * 0.05).max(24.0);
    let mut right = xs[0].1;
    let mut best: Option<(f32, f32)> = None;
    for &(lx, rx) in &xs[1..] {
        let gap = lx - right;
        if gap >= min_gutter && best.is_none_or(|(_, g)| gap > g) {
            best = Some(((right + lx) * 0.5, gap));
        }
        right = right.max(rx);
    }
    best.map(|b| b.0)
}

/// Join two adjacent tokens without inserting spaces between CJK ideographs.
pub fn join_script_aware(left: &str, right: &str) -> String {
    let Some(lc) = left.chars().last() else {
        return right.to_string();
    };
    let Some(rc) = right.chars().next() else {
        return left.to_string();
    };
    if is_cjk(lc) && is_cjk(rc) {
        format!("{left}{right}")
    } else {
        format!("{left} {right}")
    }
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xAC00..=0xD7AF
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::{LineStyle, Quad, RecognizedWord, Rect, SourceEngine};

    #[test]
    fn nms_keeps_higher_confidence_box() {
        let q = Quad::from_rect(Rect::new(10.0, 10.0, 100.0, 20.0));
        let lo = RecognizedLine::new(
            "low",
            q,
            vec![RecognizedWord::new("low", q, 0.55)],
            LineStyle::Printed,
            0.7,
            SourceEngine::PpOcrV6Small,
        );
        let hi = RecognizedLine::new(
            "high",
            q,
            vec![RecognizedWord::new("high", q, 0.95)],
            LineStyle::Printed,
            0.9,
            SourceEngine::TrOcr,
        );
        let kept = nms_lines(vec![lo, hi], 0.5);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].text, "high");
    }

    #[test]
    fn script_aware_spacing_omits_cjk_space() {
        assert_eq!(join_script_aware("Hello", "World"), "Hello World");
        assert_eq!(join_script_aware("你好", "世界"), "你好世界");
    }
}
