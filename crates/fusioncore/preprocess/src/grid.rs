//! Rows, columns and merged cells of tables that have no lines, worked out from where words stand.
//!
//! Columns are the empty strips that run through nearly all rows. The few pieces of text that cross
//! a strip are cells that span it. This takes microseconds and no model.
use std::ops::Range;

use fusion_ocr_core::Rect;

use crate::table::{GridCell, TableGrid};

/// Words of one row that stand close together.
#[derive(Clone, Copy, Debug)]
struct Chunk {
    x0: f32,
    x1: f32,
    words: usize,
}

#[derive(Clone, Debug)]
struct Row {
    top: f32,
    low: f32,
    chunks: Vec<Chunk>,
}

impl Row {
    fn middle(&self) -> f32 {
        (self.top + self.low) * 0.5
    }
}

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let at = v.len() / 2;
    *v.select_nth_unstable_by(at, f32::total_cmp).1
}

/// Boxes with their number of words, as rows from top to bottom. Boxes of a row that are less than
/// `join` of their height apart become one chunk.
fn rows_of(boxes: &[(Rect, usize)], join: f32) -> (Vec<Row>, f32) {
    let height = median(boxes.iter().map(|b| b.0.height).collect()).max(1.0);
    let mut order: Vec<&(Rect, usize)> = boxes.iter().filter(|b| b.1 > 0).collect();
    order.sort_by(|a, b| a.0.center().y.total_cmp(&b.0.center().y));
    let mut groups: Vec<(f32, Vec<&(Rect, usize)>)> = Vec::new();
    for b in order {
        let y = b.0.center().y;
        match groups.last_mut() {
            // The middle moves along, for scans that are not quite straight.
            Some((at, group)) if (y - *at).abs() < height * 0.5 => {
                group.push(b);
                *at += (y - *at) / group.len() as f32;
            }
            _ => groups.push((y, vec![b])),
        }
    }
    let rows = groups.into_iter().map(|(_, mut group)| {
        group.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        let mut row = Row {
            top: f32::MAX,
            low: f32::MIN,
            chunks: Vec::with_capacity(group.len()),
        };
        for (r, words) in group {
            row.top = row.top.min(r.y);
            row.low = row.low.max(r.bottom());
            match row.chunks.last_mut() {
                Some(c) if r.x - c.x1 < height * join => {
                    c.x1 = c.x1.max(r.right());
                    c.words += words;
                }
                _ => row.chunks.push(Chunk {
                    x0: r.x,
                    x1: r.right(),
                    words: *words,
                }),
            }
        }
        row
    });
    (rows.collect(), height)
}

/// The middles of the empty strips between columns.
fn strips(rows: &[Row], height: f32) -> Vec<f32> {
    let many = rows.iter().filter(|r| r.chunks.len() > 1).count();
    let left = rows.iter().flat_map(|r| r.chunks.first()).map(|c| c.x0);
    let right = rows.iter().flat_map(|r| r.chunks.last()).map(|c| c.x1);
    let (left, right) = (
        left.fold(f32::MAX, f32::min),
        right.fold(f32::MIN, f32::max),
    );
    let mut ends: Vec<(f32, i32)> = Vec::new();
    for r in rows {
        // A text all the way across is a title or a section, and says nothing about columns.
        let across = |c: &Chunk| r.chunks.len() == 1 && c.x1 - c.x0 > (right - left) * 0.6;
        for c in r.chunks.iter().filter(|c| !across(c)) {
            ends.extend([(c.x0, 1), (c.x1, -1)]);
        }
    }
    ends.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    // First the strips that nothing crosses, then those that a few headers or long cells do.
    let few = (many / 6).max(1) as i32;
    let mut found: Vec<(f32, f32)> = Vec::new();
    for most in 0..=few {
        let least = height * if most == 0 { 0.55 } else { 0.8 };
        let (mut depth, mut open) = (0, None);
        for &(x, step) in &ends {
            depth += step;
            match open {
                None if depth <= most => open = Some(x),
                Some(from) if depth > most => {
                    open = None;
                    let new = x - from >= least && from > left + 0.1 && x < right - 0.1;
                    if new && !found.iter().any(|f| f.0 < x && f.1 > from) {
                        found.push((from, x));
                    }
                }
                _ => {}
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Every column needs text of its own in at least two rows, or in a good part of a short table.
    let need = (many / 8).clamp(1, 3).max(usize::from(rows.len() > 3) + 1);
    loop {
        let edge = |i: usize| -> Range<f32> {
            let from = if i == 0 { f32::MIN } else { found[i - 1].0 };
            from..found.get(i).map_or(f32::MAX, |f| f.1)
        };
        let own = |i: usize| {
            let e = edge(i);
            let inside = |r: &&Row| r.chunks.iter().any(|c| c.x0 >= e.start && c.x1 <= e.end);
            rows.iter().filter(inside).count()
        };
        let Some(poor) = (0..=found.len()).find(|i| !found.is_empty() && own(*i) < need) else {
            break;
        };
        // It goes to the neighbour that is nearer.
        let gap = |i: usize| found.get(i).map_or(f32::MAX, |f| f.1 - f.0);
        let drop = match poor {
            0 => 0,
            p if gap(p) < gap(p - 1) => p,
            p => p - 1,
        };
        found.remove(drop);
    }
    found.iter().map(|f| (f.0 + f.1) * 0.5).collect()
}

/// The columns that `c` covers.
fn covered(c: &Chunk, xs: &[f32]) -> Range<usize> {
    let from = xs.partition_point(|x| *x <= c.x0);
    from..xs.partition_point(|x| *x < c.x1).max(from) + 1
}

/// Which columns of one row are filled, and how far each cell goes.
type Line = Vec<Option<Range<usize>>>;

fn line_of(row: &Row, xs: &[f32]) -> Line {
    let mut line: Line = vec![None; xs.len() + 1];
    let mut taken = 0;
    for c in &row.chunks {
        let mut at = covered(c, xs);
        at.start = at.start.max(taken.min(at.end - 1));
        taken = at.end;
        let first = at.start;
        if line[first].is_none() {
            line[first] = Some(at);
        }
    }
    line
}

/// A group of rows, its number of rows of text, and its cells.
struct Band {
    top: f32,
    low: f32,
    line: Line,
}

fn filled(line: &Line) -> usize {
    line.iter().flatten().map(|r| r.len()).sum()
}

/// Lines of text that belong to the row above become part of it.
fn bands(rows: &[Row], xs: &[f32], height: f32) -> Vec<Band> {
    let lines: Vec<Line> = rows.iter().map(|r| line_of(r, xs)).collect();
    // The distance between rows is larger than between lines of a cell, if there are such.
    let steps: Vec<f32> = rows
        .windows(2)
        .map(|w| w[1].middle() - w[0].middle())
        .collect();
    let mut sorted = steps.clone();
    sorted.sort_by(f32::total_cmp);
    let jump = sorted
        .windows(2)
        .filter(|w| w[1] > w[0] * 1.3 && w[1] - w[0] > height * 0.3)
        .max_by(|a, b| (a[1] / a[0]).total_cmp(&(b[1] / b[0])));
    let close = jump.map(|w| (w[0] + w[1]) * 0.5);
    let columns = xs.len() + 1;
    let wide: Vec<f32> = (0..columns)
        .map(|c| {
            let of = |(r, l): (&Row, &Line)| {
                let own = l[c].as_ref().filter(|at| at.len() == 1)?;
                r.chunks
                    .iter()
                    .find(|k| covered(k, xs) == *own)
                    .map(|k| k.x1 - k.x0)
            };
            rows.iter().zip(&lines).filter_map(of).fold(0.0, f32::max)
        })
        .collect();
    // How many lines a cell may have without a label at its left, if the spacing does not tell.
    let mut out: Vec<Band> = Vec::new();
    for (i, (row, line)) in rows.iter().zip(lines).enumerate() {
        let joins = out.last().is_some_and(|above| {
            let inside = line.iter().flatten().all(|at| at.len() == 1);
            let under = |c: usize| above.line[c].is_some();
            let all_under = (0..columns).all(|c| line[c].is_none() || under(c));
            let fewer = filled(&line) < columns;
            if !(inside && all_under) {
                return false;
            }
            match close {
                // Also rows whose cells all have two lines.
                Some(limit) if steps[i - 1] < limit => fewer || line[0].is_none() || i > 1,
                Some(_) => false,
                // The line above it must have been full for it to need another.
                None => {
                    line[0].is_none()
                        && filled(&line) * 2 <= columns
                        && (0..columns).filter(|c| line[*c].is_some()).all(|c| {
                            let up = rows[i - 1]
                                .chunks
                                .iter()
                                .find(|k| covered(k, xs) == (c..c + 1));
                            up.is_some_and(|k| k.words > 1 && k.x1 - k.x0 > wide[c] * 0.75)
                        })
                }
            }
        });
        match out.last_mut() {
            Some(above) if joins => above.low = above.low.max(row.low),
            _ => out.push(Band {
                top: row.top,
                low: row.low,
                line,
            }),
        }
    }
    out
}

/// A title over several columns stands in their middle, and need not reach them all. Of all ways to
/// share the columns out among the titles, takes the one where each stands best in its middle.
fn stretch_headers(rows: &[Row], bands: &mut [Band], xs: &[f32], height: f32) {
    let columns = xs.len() + 1;
    let Some(full) = bands.iter().position(|b| {
        filled(&b.line) * 5 >= columns * 4 && b.line.iter().flatten().all(|r| r.len() == 1)
    }) else {
        return;
    };
    // Where the text of each column begins and ends.
    let mut text = vec![(f32::MAX, f32::MIN); columns];
    for c in rows.iter().skip(1).flat_map(|r| &r.chunks) {
        let at = covered(c, xs);
        if at.len() == 1 {
            let t = &mut text[at.start];
            *t = (t.0.min(c.x0), t.1.max(c.x1));
        }
    }
    if text.iter().any(|t| t.0 > t.1) {
        return;
    }
    for n in 0..full.min(4) {
        let mut below = vec![false; columns];
        for r in bands[n + 1].line.iter().flatten() {
            below[r.clone()].fill(true);
        }
        let Some(row) = rows.iter().find(|r| r.top == bands[n].top) else {
            continue;
        };
        // (cost, where this cell starts, whether it has a title)
        let mut best: Vec<(f32, usize, bool)> = vec![(f32::MAX, 0, false); columns + 1];
        best[0].0 = 0.0;
        let own: Vec<(Range<usize>, f32)> = row
            .chunks
            .iter()
            .map(|c| (covered(c, xs), (c.x0 + c.x1) * 0.5))
            .collect();
        for to in 1..=columns {
            let c = to - 1;
            if !own.iter().any(|o| o.0.contains(&c)) {
                let bare = if c > 0 && below[c] { 0.8 } else { 0.0 };
                best[to] = (best[c].0 + bare, c, false);
            }
            for from in 0..to {
                let mut inside = own.iter().filter(|o| o.0.start < to && o.0.end > from);
                let (Some((cols, middle)), None) = (inside.next(), inside.next()) else {
                    continue;
                };
                let whole = cols.start >= from && cols.end <= to;
                if !whole || (from..to).any(|i| !cols.contains(&i) && !below[i]) {
                    continue;
                }
                let off = ((text[from].0 + text[to - 1].1) * 0.5 - middle).abs() / height;
                // The first column has titles of its own.
                let label = if from == 0 && cols.start > 0 {
                    1.5
                } else {
                    0.0
                };
                let cost = best[from].0 + off + label;
                if cost < best[to].0 {
                    best[to] = (cost, from, true);
                }
            }
        }
        if best[columns].0 == f32::MAX {
            continue;
        }
        let mut line: Line = vec![None; columns];
        let mut to = columns;
        while to > 0 {
            let (_, from, title) = best[to];
            if title {
                line[from] = Some(from..to);
            }
            to = from;
        }
        bands[n].line = line;
    }
}

/// How many rows the labels in the first column stand for. `None` for rows under a label.
fn stubs(bands: &[Band]) -> Vec<Option<usize>> {
    let mut span = vec![Some(1); bands.len()];
    let columns = bands.first().map_or(0, |b| b.line.len());
    if columns < 3 {
        return span;
    }
    let bare = |b: &Band| b.line[0].is_none();
    let rest = |b: &Band| filled(&b.line) + usize::from(bare(b)) >= columns;
    let Some(start) = bands.iter().position(|b| !bare(b) && rest(b)) else {
        return span;
    };
    let mut at = start;
    while at < bands.len() {
        if bare(&bands[at]) {
            at += 1;
            continue;
        }
        let more = bands[at + 1..]
            .iter()
            .take_while(|b| bare(b) && rest(b))
            .count();
        if more > 0 && rest(&bands[at]) {
            span[at] = Some(more + 1);
            span[at + 1..=at + more].fill(None);
        }
        at += more + 1;
    }
    span
}

/// The table that `boxes` make, which are known to be one. Each comes with its number of words.
pub fn open_grid(boxes: &[(Rect, usize)]) -> Option<TableGrid> {
    let (rows, height) = rows_of(boxes, 0.6);
    grid_of(&rows, height)
}

fn grid_of(rows: &[Row], height: f32) -> Option<TableGrid> {
    let xs = strips(rows, height);
    if xs.is_empty() || rows.len() < 2 {
        return None;
    }
    let left = rows.iter().flat_map(|r| r.chunks.first()).map(|c| c.x0);
    let right = rows.iter().flat_map(|r| r.chunks.last()).map(|c| c.x1);
    let ends = (
        left.fold(f32::MAX, f32::min),
        right.fold(f32::MIN, f32::max),
    );
    let mut bands = bands(rows, &xs, height);
    stretch_headers(rows, &mut bands, &xs, height);
    let down = stubs(&bands);
    let mut ys = vec![bands[0].top];
    ys.extend(bands.windows(2).map(|w| (w[0].low + w[1].top) * 0.5));
    ys.push(bands[bands.len() - 1].low);
    let mut splits = vec![ends.0];
    splits.extend(&xs);
    splits.push(ends.1);
    let columns = xs.len() + 1;
    let mut cells = Vec::with_capacity(bands.len() * columns);
    for (r, band) in bands.iter().enumerate() {
        let mut c = 0;
        while c < columns {
            let across = band.line[c].as_ref().map_or(1, |at| at.end - c);
            let rows = if c == 0 { down[r] } else { Some(1) };
            if let Some(rows) = rows {
                cells.push(GridCell {
                    row: r,
                    col: c,
                    row_span: rows,
                    col_span: across,
                    bounds: Rect::new(
                        splits[c],
                        ys[r],
                        (splits[c + across] - splits[c]).max(1.0),
                        (ys[r + rows] - ys[r]).max(1.0),
                    ),
                });
            }
            c += across;
        }
    }
    Some(TableGrid {
        bounds: Rect::new(ends.0, ys[0], ends.1 - ends.0, ys[bands.len()] - ys[0]),
        bordered: false,
        row_splits: ys,
        col_splits: splits,
        cells,
    })
}

/// Whether the rows are what they look like: a table, and not columns of running text or a list.
fn is_table(rows: &[Row], xs: &[f32]) -> bool {
    let columns = xs.len() + 1;
    let mut texts: Vec<Vec<&Chunk>> = vec![Vec::new(); columns];
    let mut crossing = 0;
    for c in rows.iter().flat_map(|r| &r.chunks) {
        let at = covered(c, xs);
        if at.len() == 1 {
            texts[at.start].push(c);
        } else {
            crossing += 1;
        }
    }
    let all: usize = texts.iter().map(Vec::len).sum();
    if crossing * 3 > all {
        return false;
    }
    let prose = |column: &Vec<&Chunk>| {
        let from = column.iter().map(|c| c.x0).fold(f32::MAX, f32::min);
        let to = column.iter().map(|c| c.x1).fold(f32::MIN, f32::max);
        let words = median(column.iter().map(|c| c.words as f32).collect());
        let wide = median(column.iter().map(|c| c.x1 - c.x0).collect());
        column.len() >= 3 && words >= 4.0 && wide > (to - from) * 0.6
    };
    let proses = texts.iter().filter(|t| prose(t)).count();
    if proses > 1 {
        return false;
    }
    let first = median(texts[0].iter().map(|c| c.words as f32).collect());
    let narrow = texts[0].iter().map(|c| c.x1 - c.x0).fold(0.0, f32::max);
    let high = rows[0].low - rows[0].top;
    // A bullet or number with text behind it is a list.
    let list = narrow < high * 1.6 && proses == 1;
    columns > 2 || (first <= 4.0 && !list && texts[0].len() * 3 >= rows.len())
}

/// Every table without lines among the words of a page, each a box with its number of words.
pub fn detect_open_tables(words: &[(Rect, usize)]) -> Vec<TableGrid> {
    let (rows, height) = rows_of(words, 0.8);
    let mut found = Vec::new();
    let mut from = 0;
    while from < rows.len() {
        if rows[from].chunks.len() < 2 {
            from += 1;
            continue;
        }
        // Rows with one text only may be a long cell, a section or the end. Two of them are the end.
        let (mut to, mut last, mut alone) = (from + 1, from + 1, 0);
        while to < rows.len() && rows[to].top - rows[to - 1].low < height * 2.5 {
            if rows[to].chunks.len() > 1 {
                (alone, last) = (0, to + 1);
            } else {
                alone += 1;
                let c = rows[to].chunks[0];
                if alone > 3 || c.words > 12 {
                    break;
                }
            }
            to += 1;
        }
        // One title over all columns but the first stands to the right of the middle.
        if from > 0 && from < last && last - from >= 2 && rows[from - 1].chunks.len() == 1 {
            let title = rows[from - 1].chunks[0];
            let part = &rows[from..last];
            let left = part.iter().map(|r| r.chunks[0].x0).fold(f32::MAX, f32::min);
            let right = part.iter().filter_map(|r| r.chunks.last()).map(|c| c.x1);
            let right = right.fold(f32::MIN, f32::max);
            let step = rows[from + 1].middle() - rows[from].middle();
            let near = rows[from].middle() - rows[from - 1].middle() < step * 1.3;
            let first = strips(part, height).first().copied();
            let middle = (title.x0 + title.x1) * 0.5;
            let over = first.is_some_and(|x| {
                let all = (middle - (left + right) * 0.5).abs();
                title.x0 > x - height && (middle - (x + right) * 0.5).abs() < all
            });
            from -= usize::from(near && over);
        }
        // A line of text that has a wide gap by chance may stand next to the table.
        let mut best = None;
        for (skip, cut) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if last - from < 3 + skip + cut {
                continue;
            }
            let part = &rows[from + skip..last - cut];
            if skip > 0 && part[0].chunks.len() < 2 || part[part.len() - 1].chunks.len() < 2 {
                continue;
            }
            let xs = strips(part, height);
            let better = best
                .as_ref()
                .is_none_or(|b: &(usize, _)| xs.len() > b.0 + 1);
            if !xs.is_empty() && better && is_table(part, &xs) {
                let mut end = last - cut;
                // The last cell may have more lines.
                while cut == 0
                    && let Some(r) = rows.get(end)
                    && r.top - rows[end - 1].low < height * 0.7
                    && let [c] = r.chunks[..]
                    && covered(&c, &xs).len() == 1
                    && covered(&c, &xs).start > 0
                {
                    end += 1;
                }
                best = Some((xs.len(), grid_of(&rows[from + skip..end], height)));
            }
        }
        found.extend(best.and_then(|b| b.1));
        from = last.max(from + 1);
    }
    found
}

#[cfg(test)]
#[path = "grid_tests.rs"]
mod tests;
