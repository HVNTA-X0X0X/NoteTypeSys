use fusion_ocr_core::{ImageBuffer, Rect};

/// Detected table grid coordinates (rows x cols) in page pixel space.
#[derive(Debug, Clone, PartialEq)]
pub struct TableGrid {
    pub bounds: Rect,
    pub bordered: bool,
    pub row_splits: Vec<f32>,
    pub col_splits: Vec<f32>,
    pub cells: Vec<GridCell>,
}

impl TableGrid {
    pub fn rows(&self) -> usize {
        self.row_splits.len().saturating_sub(1)
    }

    pub fn cols(&self) -> usize {
        self.col_splits.len().saturating_sub(1)
    }

    pub fn cell_bounds(&self, row: usize, col: usize) -> Rect {
        let x0 = self.col_splits[col];
        let x1 = self.col_splits[col + 1];
        let y0 = self.row_splits[row];
        let y1 = self.row_splits[row + 1];
        Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }
}

/// One cell of a detected table, possibly spanning several grid rows or columns.
#[derive(Debug, Clone, PartialEq)]
pub struct GridCell {
    pub row: usize,
    pub col: usize,
    pub row_span: usize,
    pub col_span: usize,
    pub bounds: Rect,
}

/// A ruling line: `pos` is its cross-axis centre, `lo..hi` its extent along the axis.
#[derive(Debug, Clone, Copy)]
struct Rule {
    pos: f32,
    lo: f32,
    hi: f32,
}

const JOIN_TOL: f32 = 6.0;

/// Detect the largest bordered table inside `region`.
pub fn detect_table_grid(bin_gray: &ImageBuffer, region: Rect) -> Option<TableGrid> {
    detect_tables(bin_gray, region)
        .into_iter()
        .max_by(|a, b| a.bounds.area().total_cmp(&b.bounds.area()))
}

/// Detect every bordered table inside `region` of a binarized page (`< 128` is ink).
///
/// Ruling lines are collected as segments, grouped by where they touch, and each group is turned
/// into a cell graph. A border missing between two neighbouring cells merges them into a span.
pub fn detect_tables(bin_gray: &ImageBuffer, region: Rect) -> Vec<TableGrid> {
    let x0 = (region.x.max(0.0) as usize).min(bin_gray.width as usize);
    let y0 = (region.y.max(0.0) as usize).min(bin_gray.height as usize);
    let x1 = (region.right().ceil().max(0.0) as usize).min(bin_gray.width as usize);
    let y1 = (region.bottom().ceil().max(0.0) as usize).min(bin_gray.height as usize);
    if x1 < x0 + 40 || y1 < y0 + 30 {
        return Vec::new();
    }
    let ink = |x: usize, y: usize| bin_gray.row(y as u32)[x] < 128;
    let hs = find_rules(x0..x1, y0..y1, ink);
    let vs = find_rules(y0..y1, x0..x1, |a, c| ink(c, a));

    // Union-find over touching horizontal (0..hs) and vertical (hs..) rules.
    let mut parent: Vec<usize> = (0..hs.len() + vs.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for (i, h) in hs.iter().enumerate() {
        for (j, v) in vs.iter().enumerate() {
            let touch = v.pos >= h.lo - JOIN_TOL
                && v.pos <= h.hi + JOIN_TOL
                && h.pos >= v.lo - JOIN_TOL
                && h.pos <= v.hi + JOIN_TOL;
            if touch {
                let (a, b) = (root(&mut parent, i), root(&mut parent, hs.len() + j));
                parent[a] = b;
            }
        }
    }
    let mut groups: Vec<(usize, Vec<Rule>, Vec<Rule>)> = Vec::new();
    for i in 0..parent.len() {
        let r = root(&mut parent, i);
        let g = match groups.iter().position(|g| g.0 == r) {
            Some(g) => g,
            None => {
                groups.push((r, Vec::new(), Vec::new()));
                groups.len() - 1
            }
        };
        if i < hs.len() {
            groups[g].1.push(hs[i]);
        } else {
            groups[g].2.push(vs[i - hs.len()]);
        }
    }
    let mut tables: Vec<TableGrid> = groups
        .iter()
        .filter_map(|(_, h, v)| build_grid(h, v))
        .collect();
    tables.sort_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y));
    tables
}

/// Find long thin ink runs. `ink(along, across)`; runs may wobble by a pixel between rows, which
/// is how anti-aliased borders binarize.
fn find_rules(
    along: std::ops::Range<usize>,
    across: std::ops::Range<usize>,
    ink: impl Fn(usize, usize) -> bool,
) -> Vec<Rule> {
    const MAX_GAP: usize = 3;
    let min_len = ((along.len() as f32 * 0.03) as usize).max(24);
    // (lo, hi, first row, last row) of merged runs.
    let mut open: Vec<(usize, usize, usize, usize)> = Vec::new();
    for c in across.clone() {
        let near = |a: usize| {
            ink(a, c)
                || (c > across.start && ink(a, c - 1))
                || (c + 1 < across.end && ink(a, c + 1))
        };
        let mut a = along.start;
        while a < along.end {
            if !near(a) {
                a += 1;
                continue;
            }
            let lo = a;
            let mut hi = a + 1;
            let mut solid = 0usize;
            while a < along.end && a - (hi - 1) <= MAX_GAP {
                if near(a) {
                    hi = a + 1;
                    solid += 1;
                }
                a += 1;
            }
            if hi - lo < min_len || solid * 10 < (hi - lo) * 9 {
                continue;
            }
            let slot = open.iter_mut().find(|o| {
                let overlap = hi.min(o.1).saturating_sub(lo.max(o.0));
                c - o.3 <= 2 && overlap * 2 > (hi - lo).min(o.1 - o.0)
            });
            match slot {
                Some(o) => *o = (o.0.min(lo), o.1.max(hi), o.2, c),
                None => open.push((lo, hi, c, c)),
            }
        }
    }
    open.into_iter()
        // The one-pixel tolerance adds two rows. Thicker shapes are filled blocks or letters.
        .filter(|o| {
            let thickness = o.3 - o.2 + 1;
            thickness <= 10 && (o.1 - o.0) >= 4 * thickness
        })
        .map(|o| Rule {
            pos: (o.2 + o.3) as f32 * 0.5,
            lo: o.0 as f32,
            hi: o.1 as f32,
        })
        .collect()
}

/// Cluster rule positions into grid lines.
fn grid_lines(rules: &[Rule]) -> Vec<f32> {
    let mut pos: Vec<f32> = rules.iter().map(|r| r.pos).collect();
    pos.sort_by(f32::total_cmp);
    let mut out = Vec::new();
    for p in pos {
        push_cluster(&mut out, p, JOIN_TOL);
    }
    out
}

/// Fraction of `lo..hi` covered by rules lying at `pos`.
fn coverage(rules: &[Rule], pos: f32, lo: f32, hi: f32) -> f32 {
    let mut spans: Vec<(f32, f32)> = rules
        .iter()
        .filter(|r| (r.pos - pos).abs() <= JOIN_TOL)
        .map(|r| (r.lo.max(lo), r.hi.min(hi)))
        .filter(|s| s.1 > s.0)
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut covered, mut at) = (0.0, lo);
    for (a, b) in spans {
        covered += (b - a.max(at)).max(0.0);
        at = at.max(b);
    }
    covered / (hi - lo).max(1.0)
}

fn build_grid(h: &[Rule], v: &[Rule]) -> Option<TableGrid> {
    let ys = grid_lines(h);
    let xs = grid_lines(v);
    if ys.len() < 2 || xs.len() < 2 || (ys.len() - 1) * (xs.len() - 1) < 2 {
        return None;
    }
    let (rows, cols) = (ys.len() - 1, xs.len() - 1);
    // Boxes joined by connector lines also touch each other, but have no closed outer frame.
    let framed = [ys[0], ys[rows]]
        .iter()
        .all(|&y| coverage(h, y, xs[0], xs[cols]) > 0.85)
        && [xs[0], xs[cols]]
            .iter()
            .all(|&x| coverage(v, x, ys[0], ys[rows]) > 0.85);
    if !framed {
        return None;
    }
    let below = |r: usize, c: usize| coverage(h, ys[r + 1], xs[c], xs[c + 1]) > 0.5;
    let right = |r: usize, c: usize| coverage(v, xs[c + 1], ys[r], ys[r + 1]) > 0.5;
    let mut taken = vec![false; rows * cols];
    let mut cells = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            if taken[r * cols + c] {
                continue;
            }
            let mut cs = 1;
            while c + cs < cols && !taken[r * cols + c + cs] && !right(r, c + cs - 1) {
                cs += 1;
            }
            let mut rs = 1;
            while r + rs < rows && (c..c + cs).all(|k| !below(r + rs - 1, k)) {
                rs += 1;
            }
            for rr in r..r + rs {
                for cc in c..c + cs {
                    taken[rr * cols + cc] = true;
                }
            }
            cells.push(GridCell {
                row: r,
                col: c,
                row_span: rs,
                col_span: cs,
                bounds: Rect::new(xs[c], ys[r], xs[c + cs] - xs[c], ys[r + rs] - ys[r]),
            });
        }
    }
    if cells.len() < 2 {
        return None;
    }
    Some(TableGrid {
        bounds: Rect::new(xs[0], ys[0], xs[cols] - xs[0], ys[rows] - ys[0]),
        bordered: true,
        row_splits: ys,
        col_splits: xs,
        cells,
    })
}

/// Detect a borderless table from text boxes: at least three consecutive rows sharing the same
/// left-aligned columns. `boxes` holds each text box with its word count.
pub fn detect_borderless_table(boxes: &[(Rect, usize)]) -> Option<TableGrid> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| boxes[a].0.center().y.total_cmp(&boxes[b].0.center().y));
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in order {
        let r = boxes[i].0;
        match rows.last_mut() {
            Some(row) if (boxes[row[0]].0.center().y - r.center().y).abs() < r.height * 0.5 => {
                row.push(i)
            }
            _ => rows.push(vec![i]),
        }
    }
    rows.iter_mut()
        .for_each(|r| r.sort_by(|&a, &b| boxes[a].0.x.total_cmp(&boxes[b].0.x)));
    let aligned = |a: &[usize], b: &[usize]| {
        a.len() == b.len()
            && a.iter().zip(b).all(|(&p, &q)| {
                (boxes[p].0.x - boxes[q].0.x).abs() < boxes[p].0.height.min(boxes[q].0.height)
            })
    };
    let mut best: Option<&[Vec<usize>]> = None;
    let mut start = 0;
    for i in 1..=rows.len() {
        let breaks = i == rows.len() || rows[i].len() < 2 || !aligned(&rows[i - 1], &rows[i]) || {
            // A large vertical gap separates unrelated blocks.
            let (a, b) = (boxes[rows[i - 1][0]].0, boxes[rows[i][0]].0);
            b.y - a.bottom() > a.height * 2.5
        };
        if breaks {
            let run = &rows[start..i];
            if run.len() >= 3 && run[0].len() >= 2 && best.is_none_or(|b| run.len() > b.len()) {
                best = Some(run);
            }
            start = i;
        }
    }
    let run = best?;
    let cols = run[0].len();
    // Side-by-side prose columns align too; table cells are short.
    let words: Vec<usize> = run.iter().flatten().map(|&i| boxes[i].1).collect();
    let mean = words.iter().sum::<usize>() as f32 / words.len() as f32;
    if mean > if cols == 2 { 2.5 } else { 4.0 } {
        return None;
    }
    let fold = |c: usize, f: fn(f32, f32) -> f32, init: f32, g: fn(&Rect) -> f32| {
        run.iter().map(|r| g(&boxes[r[c]].0)).fold(init, f)
    };
    let mut xs = vec![fold(0, f32::min, f32::INFINITY, |r| r.x)];
    for c in 1..cols {
        let left_end = fold(c - 1, f32::max, 0.0, |r| r.right());
        let next = fold(c, f32::min, f32::INFINITY, |r| r.x);
        if next <= left_end {
            return None;
        }
        xs.push((left_end + next) * 0.5);
    }
    xs.push(fold(cols - 1, f32::max, 0.0, |r| r.right()));
    let row_edge = |r: &[usize], top: bool| {
        let it = r.iter().map(|&i| {
            if top {
                boxes[i].0.y
            } else {
                boxes[i].0.bottom()
            }
        });
        if top {
            it.fold(f32::INFINITY, f32::min)
        } else {
            it.fold(0.0, f32::max)
        }
    };
    let mut ys = vec![row_edge(&run[0], true)];
    ys.extend(
        run.windows(2)
            .map(|w| (row_edge(&w[0], false) + row_edge(&w[1], true)) * 0.5),
    );
    ys.push(row_edge(&run[run.len() - 1], false));
    let mut grid = TableGrid {
        bounds: Rect::new(xs[0], ys[0], xs[cols] - xs[0], ys[run.len()] - ys[0]),
        bordered: false,
        row_splits: ys,
        col_splits: xs,
        cells: Vec::new(),
    };
    for row in 0..run.len() {
        for col in 0..cols {
            let bounds = grid.cell_bounds(row, col);
            grid.cells.push(GridCell {
                row,
                col,
                row_span: 1,
                col_span: 1,
                bounds,
            });
        }
    }
    Some(grid)
}

fn push_cluster(out: &mut Vec<f32>, val: f32, min_dist: f32) {
    if let Some(last) = out.last_mut() {
        if (val - *last).abs() <= min_dist {
            *last = (*last + val) * 0.5;
            return;
        }
    }
    out.push(val);
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    #[test]
    fn detects_bordered_2x2_table() {
        let w = 120u32;
        let h = 90u32;
        let mut data = vec![255u8; (w * h) as usize];
        for &ry in &[10u32, 40, 70] {
            for x in 10..110 {
                data[(ry * w + x) as usize] = 0;
            }
        }
        for &cx in &[10u32, 60, 109] {
            for y in 10..=70 {
                data[(y * w + cx) as usize] = 0;
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let grid = detect_table_grid(&img, Rect::new(0.0, 0.0, w as f32, h as f32)).unwrap();
        assert!(grid.bordered);
        assert_eq!(grid.rows(), 2);
        assert_eq!(grid.cols(), 2);
    }

    fn draw(
        w: usize,
        h: usize,
        hs: &[(usize, usize, usize)],
        vs: &[(usize, usize, usize)],
    ) -> ImageBuffer {
        let mut d = vec![255u8; w * h];
        for &(y, a, b) in hs {
            for x in a..b {
                d[y * w + x] = 0;
                d[(y + 1) * w + x] = 0;
            }
        }
        for &(x, a, b) in vs {
            for y in a..b {
                d[y * w + x] = 0;
                d[y * w + x + 1] = 0;
            }
        }
        ImageBuffer::new(w as u32, h as u32, PixelFormat::Gray8, d).unwrap()
    }

    #[test]
    fn small_table_on_large_page_with_spans() {
        // 3 rows x 3 columns filling a fraction of the page; the header spans columns 1-2.
        let img = draw(
            900,
            700,
            &[
                (100, 50, 352),
                (140, 50, 352),
                (180, 50, 352),
                (220, 50, 352),
            ],
            &[
                (50, 100, 222),
                (150, 100, 222),
                (250, 140, 222),
                (350, 100, 222),
            ],
        );
        let t = detect_tables(&img, Rect::new(0.0, 0.0, 900.0, 700.0));
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].rows(), t[0].cols(), t[0].cells.len()), (3, 3, 8));
        assert!(t[0]
            .cells
            .iter()
            .any(|c| (c.row, c.col, c.row_span, c.col_span) == (0, 1, 1, 2)));
    }

    #[test]
    fn connected_diagram_boxes_are_not_a_table() {
        let img = draw(
            500,
            200,
            &[
                (50, 40, 160),
                (120, 40, 160),
                (50, 300, 420),
                (120, 300, 420),
                (85, 160, 300),
            ],
            &[
                (40, 50, 122),
                (158, 50, 122),
                (300, 50, 122),
                (418, 50, 122),
            ],
        );
        assert!(detect_tables(&img, Rect::new(0.0, 0.0, 500.0, 200.0)).is_empty());
    }

    #[test]
    fn borderless_columns_but_not_prose_columns() {
        let mut b = Vec::new();
        for r in 0..4 {
            for c in 0..3 {
                b.push((
                    Rect::new(40.0 + c as f32 * 150.0, 40.0 + r as f32 * 34.0, 80.0, 20.0),
                    1,
                ));
            }
        }
        let t = detect_borderless_table(&b).unwrap();
        assert_eq!((t.rows(), t.cols(), t.bordered), (4, 3, false));
        let prose: Vec<_> = b.iter().map(|&(r, _)| (r, 7)).collect();
        assert!(detect_borderless_table(&prose).is_none());
    }
}
