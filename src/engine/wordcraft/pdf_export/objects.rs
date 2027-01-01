//! What stands between paragraphs: tables, pictures, formulas, charts and the like.

use resvg::tiny_skia::{PathSegment, Point};
use resvg::usvg;

use super::paragraph::Shape;
use super::*;

/// Space between the edge of a cell and its text.
const CELL: (f32, f32) = (6.0, 3.5);
const DARK: [u8; 3] = [26, 26, 30];

/// A row of a table ready to be drawn. A row higher than a page becomes several.
struct Row {
    /// Column, how many columns and rows it covers, and its text.
    cells: Vec<(usize, usize, usize, Vec<Line>)>,
    height: f32,
    index: usize,
    /// The next row belongs to it.
    joined: bool,
}

impl Writer<'_> {
    pub(super) fn new_page(&mut self) {
        let paper = self.paper().clone();
        self.sheet(paper);
    }

    pub(super) fn block(&mut self, block: &DocBlock, next: Option<&DocBlock>, formulas: &mut u32) {
        if !matches!(block, DocBlock::Paragraph { .. }) {
            self.open_list = None;
        }
        match block {
            DocBlock::Float(f) => self.float(f),
            DocBlock::Paragraph { .. } => self.paragraph(block, next),
            DocBlock::Table(t) => self.table(t),
            DocBlock::Image {
                asset_key,
                width_pct,
                align,
                wrap,
                side_note,
                caption,
                ..
            } => self.picture(asset_key, *width_pct, *align, *wrap, side_note, caption),
            DocBlock::Equation {
                latex,
                caption,
                numbered,
                ..
            } => {
                if *numbered {
                    *formulas += 1;
                }
                self.formula(latex, caption, numbered.then_some(*formulas));
            }
            DocBlock::Chart(c) => self.chart(c),
            DocBlock::SmartArt(s) => self.diagram(s),
            DocBlock::WordArt(w) => self.word_art(w),
            DocBlock::FormControl(f) => self.control(f),
            DocBlock::PageBreak { .. } => self.new_page(),
            DocBlock::SectionBreak {
                next_page,
                landscape,
                columns,
                ..
            } => {
                let mut paper = self.paper().clone();
                if landscape.is_some_and(|l| l != (paper.w > paper.h)) {
                    std::mem::swap(&mut paper.w, &mut paper.h);
                }
                if let Some(n) = columns {
                    paper.columns = usize::from(*n).clamp(1, 3);
                }
                let own = self.paper();
                if *next_page || paper.columns != own.columns || paper.w != own.w {
                    self.sheet(paper);
                }
            }
        }
    }

    /// Text in one style, broken to a width.
    /// A text box or a shape at its own place on the page. It takes no room in the column.
    fn float(&mut self, f: &crate::engine::wordcraft::Floating) {
        use crate::engine::wordcraft::FloatShape;
        let of = |color: u32| (color != 0).then(|| u32_rgb(color));
        let (x, y) = (f.x_mm * MM, f.y_mm * MM);
        let (w, h) = (f.w_mm * MM, f.h_mm * MM);
        let (fill, line) = (of(f.fill), of(f.line));
        let tall = self.paper().h;
        let holds_text = f.shape.holds_text() && !f.text.is_empty();
        let mc = if holds_text {
            self.begin_artifact();
            None
        } else {
            let alt = (!f.text.trim().is_empty()).then(|| f.text.trim().to_owned());
            let fig = self
                .tags
                .add_elem(self.tags.root(), StructRole::Figure, alt);
            self.begin_mcid(StructRole::Figure, fig)
        };
        match f.shape {
            FloatShape::Line | FloatShape::Arrow => {
                let color = rgb(line.unwrap_or([51; 3]));
                let (a, b) = ((x, tall - y), (x + w, tall - y - h));
                let _ = writeln!(
                    self.page().ops,
                    "q {color} RG {color} rg 1 w {:.2} {:.2} m {:.2} {:.2} l S",
                    a.0,
                    a.1,
                    b.0,
                    b.1
                );
                if f.shape == FloatShape::Arrow {
                    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(0.1);
                    let (dx, dy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
                    let base = (b.0 - dx * 8.0, b.1 - dy * 8.0);
                    let _ = writeln!(
                        self.page().ops,
                        "{:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l f",
                        b.0,
                        b.1,
                        base.0 - dy * 3.5,
                        base.1 + dx * 3.5,
                        base.0 + dy * 3.5,
                        base.1 - dx * 3.5
                    );
                }
                let _ = writeln!(self.page().ops, "Q");
            }
            FloatShape::Ellipse => {
                let (rx, ry) = (w / 2.0, h / 2.0);
                let (cx, cy) = (x + rx, tall - y - ry);
                let (kx, ky) = (rx * 0.5523, ry * 0.5523);
                let paint = match (fill, line) {
                    (Some(_), Some(_)) => "b",
                    (Some(_), None) => "f",
                    (None, _) => "s",
                };
                let _ = writeln!(
                    self.page().ops,
                    "q {} rg {} RG 1 w {:.2} {cy:.2} m \
                     {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c \
                     {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c \
                     {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c \
                     {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c {paint} Q",
                    rgb(fill.unwrap_or([255; 3])),
                    rgb(line.unwrap_or([51; 3])),
                    cx + rx,
                    cx + rx,
                    cy + ky,
                    cx + kx,
                    cy + ry,
                    cy + ry,
                    cx - kx,
                    cy + ry,
                    cx - rx,
                    cy + ky,
                    cx - rx,
                    cx - rx,
                    cy - ky,
                    cx - kx,
                    cy - ry,
                    cy - ry,
                    cx + kx,
                    cy - ry,
                    cx + rx,
                    cy - ky,
                    cx + rx,
                );
            }
            _ => {
                let round = if f.shape == FloatShape::Rounded {
                    8.0
                } else {
                    0.0
                };
                self.round([x, y, w, h], round, fill, line.map(|c| (c, 1.0)));
            }
        }
        if holds_text {
            self.end_artifact();
            let p_elem = self.tags.add_elem(self.tags.root(), StructRole::P, None);
            let text_mc = self.begin_mcid(StructRole::P, p_elem);
            let ink = self.plain(self.meta.default_size_pt as f32, false, false, [17; 3]);
            let mut down = y + 4.0;
            for part in f.text.split('\n') {
                for row in self.text(part, ink.clone(), (w - 10.0).max(10.0), 0) {
                    self.line(&row, x + 5.0, down);
                    down += row.height;
                }
            }
            self.end_mcid(text_mc);
        } else {
            self.end_mcid(mc);
        }
    }

    fn text(&mut self, text: &str, ink: Ink, width: f32, align: u8) -> Vec<Line> {
        let ink = self.ink(ink);
        let letters: Vec<_> = text.chars().map(|c| (c, ink)).collect();
        let bits = self.bits(&letters);
        let shape = Shape {
            width,
            first: 0.0,
            rest: 0.0,
            align,
            tabs: &[],
            spacing: 0.0,
        };
        self.lines(&bits, shape, ink)
    }

    fn caption(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let (x, w) = self.span();
        let ink = self.plain(9.0, false, true, GREY);
        let elem = self.tags.add_elem(self.tags.root(), StructRole::P, None);
        for line in self.text(text.trim(), ink, w, 1) {
            self.need(line.height);
            let mc = self.begin_mcid(StructRole::P, elem);
            self.line(&line, x, self.y);
            self.end_mcid(mc);
            self.down(line.height);
        }
    }

    /// The title above a table or chart, together with the first `more` points of what follows.
    fn title(&mut self, text: &str, more: f32) {
        if text.trim().is_empty() {
            self.need(more);
            return;
        }
        let (_, w) = self.span();
        let ink = self.plain(self.size_of(0), true, false, DARK);
        let lines = self.text(text.trim(), ink, w, 0);
        self.need(lines.iter().map(|l| l.height).sum::<f32>() + 5.0 + more);
        let (x, _) = self.span();
        let elem = self.tags.add_elem(self.tags.root(), StructRole::P, None);
        let mc = self.begin_mcid(StructRole::P, elem);
        for line in lines {
            self.line(&line, x, self.y);
            self.down(line.height);
        }
        self.end_mcid(mc);
        self.down(5.0);
    }

    fn table(&mut self, table: &DocTable) {
        let mut table = table.clone();
        table.ensure_grid_invariants();
        let cols = table.col_count();
        if cols == 0 || table.rows.is_empty() {
            return;
        }
        let (_, full) = self.span();
        let sum: f32 = table.col_weights.iter().sum::<f32>().max(0.1);
        let mut edges = vec![0.0];
        for w in &table.col_weights {
            edges.push(edges[edges.len() - 1] + full * w / sum);
        }
        let size = (self.size_of(0) - 1.0).max(7.0);
        let tall = self.paper().tall() - 40.0;
        let mut rows = self.rows(&table, &edges, size);
        // The rows of a cell that covers several stay together if a page has room for them.
        let mut covered = 0;
        for row in &mut rows {
            let deep = row.cells.iter().map(|c| c.2).max().unwrap_or(1);
            covered = covered.max(row.index + deep);
            row.joined = row.index + 1 < covered;
        }
        let head = if table.header_row {
            rows.iter()
                .take_while(|r| r.index == 0)
                .map(|r| r.height)
                .sum()
        } else {
            0.0
        };
        let second = rows.iter().find(|r| r.index == 1).map_or(0.0, |r| r.height);
        self.title(&table.caption, (head + second).min(tall));
        let table_elem = self
            .tags
            .add_elem(self.tags.root(), StructRole::Table, None);
        let mut at = 0;
        let mut first_here = 0;
        while at < rows.len() {
            let mut end = at + 1;
            while end < rows.len() && rows[end - 1].joined {
                end += 1;
            }
            let height: f32 = rows[at..end].iter().map(|r| r.height).sum();
            if height > tall {
                end = at + 1;
            }
            let height: f32 = rows[at..end].iter().map(|r| r.height).sum();
            if height > self.room() + 0.1 && !self.at_top() {
                self.cells(&table, &rows, first_here..at, &edges, table_elem);
                first_here = at;
                self.next();
                if table.header_row && at > 0 && rows[at].index > 0 && head < tall / 2.0 {
                    let n = rows.iter().take_while(|r| r.index == 0).count();
                    self.advance(&rows[..n]);
                    self.cells(&table, &rows, 0..n, &edges, table_elem);
                }
            }
            self.advance(&rows[at..end]);
            at = end;
        }
        self.cells(&table, &rows, first_here..rows.len(), &edges, table_elem);
        self.down(8.0);
    }

    fn advance(&mut self, rows: &[Row]) {
        self.down(rows.iter().map(|r| r.height).sum());
    }

    fn rows(&mut self, table: &DocTable, edges: &[f32], size: f32) -> Vec<Row> {
        let cols = table.col_count();
        let most = self.paper().tall() - 60.0;
        let mut rows: Vec<Row> = Vec::new();
        for r in 0..table.rows.len() {
            let head = r == 0 && table.header_row;
            let mut cells = Vec::new();
            for c in 0..cols {
                let wide = usize::from(table.span_at(r, c)).min(cols - c);
                let deep = usize::from(table.row_span_at(r, c)).min(table.rows.len() - r);
                if wide == 0 || deep == 0 {
                    continue;
                }
                let width = (edges[c + wide] - edges[c] - 2.0 * CELL.0).max(8.0);
                let look = table.look(r, c);
                let on = table.style == DocTableStyle::Bold && head;
                let color = match look.style.color {
                    0 if on => [255; 3],
                    0 => DARK,
                    c => u32_rgb(c),
                };
                let of = look.style.points().unwrap_or(size);
                let mut ink = self.plain(
                    of,
                    head || look.style.has(BOLD),
                    look.style.has(ITALIC),
                    color,
                );
                if look.style.font != 0 {
                    ink.look.font = look.style.font;
                }
                ink.underline = look.style.has(UNDERLINE);
                ink.strike = look.style.has(STRIKE);
                let mut lines = Vec::new();
                for line in table.display_cell(r, c).split('\n') {
                    lines.extend(self.text(line, ink.clone(), width, look.align));
                }
                cells.push((c, wide, deep, lines));
            }
            let least = size * 1.2 + 2.0 * CELL.1;
            let tall = |lines: &[Line]| lines.iter().map(|l| l.height).sum::<f32>();
            let height = cells
                .iter()
                .filter(|c| c.2 == 1)
                .map(|c| tall(&c.3) + 2.0 * CELL.1)
                .fold(least, f32::max);
            if height <= most {
                rows.push(Row {
                    cells,
                    height,
                    index: r,
                    joined: false,
                });
                continue;
            }
            // A row higher than a page goes on over the next ones.
            while cells.iter().any(|c| !c.3.is_empty()) {
                let mut height = least;
                let part = cells.iter_mut().map(|(c, wide, _, lines)| {
                    let mut used = 2.0 * CELL.1;
                    let fits = lines.iter().take_while(|l| {
                        used += l.height;
                        used <= most
                    });
                    let n = fits.count().max(1).min(lines.len());
                    let here: Vec<Line> = lines.drain(..n).collect();
                    height = height.max(tall(&here) + 2.0 * CELL.1);
                    (*c, *wide, 1, here)
                });
                let cells = part.collect();
                rows.push(Row {
                    cells,
                    height,
                    index: r,
                    joined: false,
                });
            }
        }
        // A cell over several rows that needs more than they have makes the last one higher.
        for i in 0..rows.len() {
            for c in 0..rows[i].cells.len() {
                let (_, _, deep, lines) = &rows[i].cells[c];
                let end = (i + deep).min(rows.len());
                let needs = lines.iter().map(|l| l.height).sum::<f32>() + 2.0 * CELL.1;
                let has: f32 = rows[i..end].iter().map(|r| r.height).sum();
                if *deep > 1 && needs > has {
                    rows[end - 1].height += needs - has;
                }
            }
        }
        rows
    }

    /// Draws rows that were already given their room: they end at `self.y`.
    fn cells(
        &mut self,
        table: &DocTable,
        rows: &[Row],
        range: std::ops::Range<usize>,
        edges: &[f32],
        table_elem: usize,
    ) {
        if range.is_empty() {
            return;
        }
        let (x, _) = self.span();
        let mut y = self.y - rows[range.clone()].iter().map(|r| r.height).sum::<f32>();
        let accent = self.words.theme.colors().1;
        let line = match table.style {
            DocTableStyle::Accent => thin(accent, 0.45),
            DocTableStyle::Minimal => [226; 3],
            _ => [196, 196, 201],
        };
        let (sides, across) = match table.style {
            DocTableStyle::Plain => (false, false),
            DocTableStyle::Lines => (false, true),
            _ => (true, true),
        };
        for i in range.clone() {
            let row = &rows[i];
            let head = row.index == 0 && table.header_row;
            let tr = self.tags.add_elem(table_elem, StructRole::TR, None);
            for (c, wide, deep, lines) in &row.cells {
                let end = (i + deep).min(range.end);
                let height: f32 = rows[i..end].iter().map(|r| r.height).sum();
                let area = [x + edges[*c], y, edges[c + wide] - edges[*c], height];
                let look = table.look(row.index, *c);
                let banded = !matches!(table.style, DocTableStyle::Plain | DocTableStyle::Lines);
                let fill = if look.fill != 0 {
                    Some(u32_rgb(look.fill))
                } else if head && table.style == DocTableStyle::Bold {
                    Some(accent)
                } else if !banded {
                    None
                } else if head && table.style == DocTableStyle::Accent {
                    Some(thin(accent, 0.18))
                } else if head {
                    Some([238, 239, 242])
                } else if table.banded_rows && row.index % 2 == 1 {
                    Some([248, 248, 250])
                } else {
                    None
                };
                if fill.is_some() || sides || across {
                    self.begin_artifact();
                    if let Some(fill) = fill {
                        self.rect(area, fill);
                    }
                    let page = self.page();
                    let foot = page.paper.h - y - height;
                    if sides {
                        let _ = writeln!(
                            page.ops,
                            "{} RG 0.5 w {:.2} {foot:.2} {:.2} {height:.2} re S",
                            rgb(line),
                            area[0],
                            area[2],
                        );
                    } else if across {
                        let _ = writeln!(
                            page.ops,
                            "{} RG 0.5 w {:.2} {foot:.2} m {:.2} {foot:.2} l S",
                            rgb(line),
                            area[0],
                            area[0] + area[2],
                        );
                    }
                    self.end_artifact();
                }
                let cell_role = if head { StructRole::TH } else { StructRole::TD };
                let cell_elem = self.tags.add_elem(tr, cell_role, None);
                let spare = height - 2.0 * CELL.1 - lines.iter().map(|l| l.height).sum::<f32>();
                let mut at = y + CELL.1 + spare.max(0.0) * f32::from(look.valign) / 2.0;
                if !lines.is_empty() {
                    let mc = self.begin_mcid(cell_role, cell_elem);
                    for l in lines {
                        self.line(l, area[0] + CELL.0, at);
                        at += l.height;
                    }
                    self.end_mcid(mc);
                }
            }
            y += row.height;
        }
    }

    /// The number of a picture in the PDF, the same one each time it is shown.
    fn picture_no(&mut self, key: &str) -> Option<usize> {
        if let Some(i) = self.pictures.iter().position(|p| p.key == key) {
            return Some(i);
        }
        let bytes = self.assets.files.get(key)?;
        let bytes: &[u8] = bytes;
        let picture = jpeg_as_it_is(bytes).or_else(|| {
            let (w, h, data) = decode_rgb_for_pdf(bytes)?;
            Some(((w, h), data, None))
        })?;
        self.pictures.push(Picture {
            key: key.to_owned(),
            size: picture.0,
            data: picture.1,
            jpeg: picture.2,
        });
        Some(self.pictures.len() - 1)
    }

    fn picture(
        &mut self,
        key: &str,
        share: f32,
        align: u8,
        wrap: ImageWrap,
        side: &str,
        caption: &str,
    ) {
        let Some(n) = self.picture_no(key) else {
            self.caption(caption);
            return;
        };
        let (_, column) = self.span();
        let (pw, ph) = self.pictures[n].size;
        let beside = wrap != ImageWrap::Inline;
        let most = if beside {
            (column - 12.0) / 2.0
        } else {
            column
        };
        let mut w = most * share.clamp(0.1, 1.0);
        let mut h = w * ph as f32 / pw.max(1) as f32;
        let tall = self.paper().tall() - if caption.trim().is_empty() { 0.0 } else { 24.0 };
        if h > tall {
            w *= tall / h;
            h = tall;
        }
        let words = if beside && !side.trim().is_empty() {
            let ink = self.plain(self.size_of(0), false, false, DARK);
            self.text(side.trim_end(), ink, column - w - 12.0, 0)
        } else {
            Vec::new()
        };
        let words_h: f32 = words.iter().map(|l| l.height).sum();
        let height = h.max(words_h).min(tall);
        self.need(height + if caption.trim().is_empty() { 0.0 } else { 18.0 });
        let (x, column) = self.span();
        let at = match (wrap, align) {
            (ImageWrap::FloatRight, _) | (ImageWrap::Inline, 2) => x + column - w,
            (ImageWrap::FloatLeft, _) => x,
            _ => x + (column - w) / 2.0,
        };
        let top = self.y;
        let alt = self
            .words
            .alts
            .get(key)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let c = caption.trim();
                (!c.is_empty()).then_some(c)
            })
            .unwrap_or("Image")
            .to_owned();
        let fig = self
            .tags
            .add_elem(self.tags.root(), StructRole::Figure, Some(alt));
        let mc = self.begin_mcid(StructRole::Figure, fig);
        let page = self.page();
        let y = page.paper.h - top - h;
        let _ = writeln!(page.ops, "q {w:.2} 0 0 {h:.2} {at:.2} {y:.2} cm /P{n} Do Q");
        self.end_mcid(mc);
        let from = if wrap == ImageWrap::FloatLeft {
            x + w + 12.0
        } else {
            x
        };
        let mut y = top;
        if !words.is_empty() {
            let side_elem = self.tags.add_elem(self.tags.root(), StructRole::P, None);
            let side_mc = self.begin_mcid(StructRole::P, side_elem);
            for line in &words {
                if y + line.height > top + height + 0.1 {
                    break;
                }
                self.line(line, from, y);
                y += line.height;
            }
            self.end_mcid(side_mc);
        }
        self.down(height + 5.0);
        self.caption(caption);
        self.down(6.0);
    }

    fn formula(&mut self, latex: &str, caption: &str, number: Option<u32>) {
        /// Size it is set in before it is scaled, so that nothing is rounded away.
        const EM: f32 = 40.0;
        let size = self.size_of(0) * 1.2;
        let alt = if caption.trim().is_empty() {
            latex.trim().to_owned()
        } else {
            format!("{}: {}", caption.trim(), latex.trim())
        };
        let tree = crate::engine::latex_svg::latex_to_svg(latex, "#1A1A1E", EM)
            .ok()
            .and_then(|svg| usvg::Tree::from_str(&svg.svg, &usvg::Options::default()).ok());
        let Some(tree) = tree else {
            // Better the source than nothing.
            let (x, w) = self.span();
            let ink = self.plain(size, false, true, DARK);
            let elem = self
                .tags
                .add_elem(self.tags.root(), StructRole::Formula, Some(alt));
            for line in self.text(latex, ink, w, 1) {
                self.need(line.height);
                let mc = self.begin_mcid(StructRole::Formula, elem);
                self.line(&line, x, self.y);
                self.end_mcid(mc);
                self.down(line.height);
            }
            return self.caption(caption);
        };
        let (_, column) = self.span();
        let edge = if number.is_some() { 36.0 } else { 0.0 };
        let k = (size / EM).min((column - 2.0 * edge) / tree.size().width());
        let (w, h) = (tree.size().width() * k, tree.size().height() * k);
        self.need(h + 6.0);
        let (x, column) = self.span();
        let left = x + (column - w) / 2.0;
        let y = self.y;
        let elem = self
            .tags
            .add_elem(self.tags.root(), StructRole::Formula, Some(alt));
        let mc = self.begin_mcid(StructRole::Formula, elem);
        let page = self.page();
        let top = page.paper.h - y;
        let _ = writeln!(page.ops, "q {k:.4} 0 0 {:.4} {left:.2} {top:.2} cm", -k);
        shapes(tree.root(), &mut page.ops);
        page.ops.push_str("Q\n");
        if let Some(n) = number {
            let ink = self.plain(self.size_of(0), false, false, DARK);
            let place = (x + column, y + h / 2.0 + ink.size * 0.35);
            self.label(&format!("({n})"), place, 1.0, &ink);
        }
        self.end_mcid(mc);
        self.down(h + 4.0);
        self.caption(caption);
        self.down(4.0);
    }

    fn chart(&mut self, chart: &DocChart) {
        const H: f32 = 150.0;
        self.title(&chart.title, H);
        let alt = if chart.title.trim().is_empty() {
            "Chart".to_owned()
        } else if chart.categories.is_empty() {
            chart.title.trim().to_owned()
        } else {
            format!("{}: {}", chart.title.trim(), chart.categories.join(", "))
        };
        let fig = self
            .tags
            .add_elem(self.tags.root(), StructRole::Figure, Some(alt));
        let mc = self.begin_mcid(StructRole::Figure, fig);
        let (x, w) = self.span();
        let top = self.y;
        let accent = self.words.theme.colors().1;
        let small = self.plain(8.0, false, false, GREY);
        let n = chart.values.len().max(1) as f32;
        let most = chart.values.iter().copied().fold(0.0, f64::max).max(1e-6);
        let part = |v: f64| (v.max(0.0) / most) as f32;
        let (floor, high) = (top + H - 16.0, H - 34.0);
        if chart.kind == ChartKind::Pie {
            let sum: f64 = chart.values.iter().map(|v| v.max(0.0)).sum();
            let r = H * 0.44;
            let (cx, cy) = (x + r + 8.0, top + H / 2.0);
            let mut turn = -std::f32::consts::FRAC_PI_2;
            for (i, v) in chart.values.iter().enumerate() {
                let color = thin(accent, (1.0 - i as f32 * 0.14).max(0.3));
                let sweep = (v.max(0.0) / sum.max(1e-6)) as f32 * std::f32::consts::TAU;
                self.slice((cx, cy), r, turn, sweep, color);
                turn += sweep;
                let y = top + 16.0 + i as f32 * 16.0;
                self.round([cx + r + 22.0, y - 7.0, 8.0, 8.0], 2.0, Some(color), None);
                let name = chart.categories.get(i).map_or("", String::as_str);
                let share = v.max(0.0) / sum.max(1e-6) * 100.0;
                let text = format!("{name}: {} ({share:.0} %)", number(*v));
                let ink = self.plain(9.0, false, false, DARK);
                self.label(&text, (cx + r + 36.0, y), 0.0, &ink);
            }
        } else {
            for k in 0..=4 {
                let y = floor - high * k as f32 / 4.0;
                self.rule((x, y), (x + w, y), 0.4, [225; 3]);
            }
            let bar = chart.kind == ChartKind::Bar;
            let slot = w / n;
            let mut before: Option<(f32, f32)> = None;
            for (i, v) in chart.values.iter().enumerate() {
                let cx = x + slot * (i as f32 + 0.5);
                let y = floor - high * part(*v);
                if bar {
                    let wide = (slot * 0.6).min(64.0);
                    let area = [cx - wide / 2.0, y, wide, (floor - y).max(1.0)];
                    self.round(area, 3.0, Some(accent), None);
                } else {
                    if let Some(from) = before {
                        self.rule(from, (cx, y), 1.6, accent);
                    }
                    self.round([cx - 2.8, y - 2.8, 5.6, 5.6], 2.8, Some(accent), None);
                    before = Some((cx, y));
                }
                self.label(&number(*v), (cx, y - 5.0), 0.5, &small);
                if let Some(name) = chart.categories.get(i) {
                    self.label(name, (cx, floor + 11.0), 0.5, &small);
                }
            }
        }
        self.end_mcid(mc);
        self.down(H + 8.0);
    }

    fn slice(&mut self, c: (f32, f32), r: f32, from: f32, sweep: f32, color: [u8; 3]) {
        if sweep <= 0.0 {
            return;
        }
        let page = self.page();
        let h = page.paper.h;
        let _ = write!(
            page.ops,
            "{} rg 1 1 1 RG 0.8 w {:.2} {:.2} m ",
            rgb(color),
            c.0,
            h - c.1
        );
        let steps = (sweep / 0.7).ceil().max(1.0);
        let step = sweep / steps;
        // How far the handles of a curve reach that follows a circle.
        let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
        let point = |a: f32| (c.0 + r * a.cos(), c.1 + r * a.sin());
        let start = point(from);
        let _ = write!(page.ops, "{:.2} {:.2} l ", start.0, h - start.1);
        for i in 0..steps as u32 {
            let (a, b) = (from + step * i as f32, from + step * (i + 1) as f32);
            let (p, q) = (point(a), point(b));
            let _ = write!(
                page.ops,
                "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                p.0 - k * a.sin(),
                h - (p.1 + k * a.cos()),
                q.0 + k * b.sin(),
                h - (q.1 - k * b.cos()),
                q.0,
                h - q.1
            );
        }
        page.ops.push_str("h B\n");
    }

    fn diagram(&mut self, art: &DocSmartArt) {
        let (_, w) = self.span();
        let accent = self.words.theme.colors().1;
        let n = art.nodes.len();
        if n == 0 {
            return;
        }
        let per = match art.kind {
            SmartArtKind::Matrix => 2,
            SmartArtKind::Hierarchy => (n - 1).clamp(1, 4),
            _ => n.min(4),
        };
        let gap = 18.0;
        let box_w = (w - gap * (per as f32 - 1.0)) / per as f32;
        let tree = art.kind == SmartArtKind::Hierarchy;
        let mut rows: Vec<Vec<Vec<Line>>> = Vec::new();
        let mut nodes = art.nodes.iter();
        let mut take = if tree { 1 } else { per };
        loop {
            let mut row = Vec::new();
            for node in nodes.by_ref().take(take) {
                let ink = self.plain(9.5, true, false, DARK);
                row.push(self.text(node, ink, box_w - 16.0, 1));
            }
            if row.is_empty() {
                break;
            }
            rows.push(row);
            take = per;
        }
        let tall = |cell: &Vec<Line>| cell.iter().map(|l| l.height).sum::<f32>();
        let heights: Vec<f32> = rows
            .iter()
            .map(|r| r.iter().map(tall).fold(0.0, f32::max) + 16.0)
            .collect();
        let all = heights.iter().map(|h| h + gap).sum::<f32>();
        self.title(&art.title, all.min(self.paper().tall() - 40.0));
        let alt = if art.title.trim().is_empty() {
            art.nodes.join(", ")
        } else {
            format!("{}: {}", art.title.trim(), art.nodes.join(", "))
        };
        let fig = self
            .tags
            .add_elem(self.tags.root(), StructRole::Figure, Some(alt));
        let (x, w) = self.span();
        let line = thin(accent, 0.5);
        for (r, (row, height)) in rows.iter().zip(&heights).enumerate() {
            self.need(*height);
            let mc = self.begin_mcid(StructRole::Figure, fig);
            let y = self.y;
            let wide = row.len() as f32 * (box_w + gap) - gap;
            let left = if tree { x + (w - wide) / 2.0 } else { x };
            for (i, cell) in row.iter().enumerate() {
                let bx = left + i as f32 * (box_w + gap);
                let mid = (bx + box_w / 2.0, y + height / 2.0);
                if tree && r == 1 {
                    let middle = x + w / 2.0;
                    self.rule((middle, y - gap), (middle, y - gap / 2.0), 0.8, line);
                    self.rule((middle, y - gap / 2.0), (mid.0, y - gap / 2.0), 0.8, line);
                    self.rule((mid.0, y - gap / 2.0), (mid.0, y), 0.8, line);
                }
                let shade = if tree && r == 0 { 0.2 } else { 0.12 };
                let area = [bx, y, box_w, *height];
                self.round(area, 6.0, Some(thin(accent, shade)), Some((line, 0.8)));
                let mut at = mid.1 - tall(cell) / 2.0;
                for l in cell {
                    self.line(l, bx + 8.0, at);
                    at += l.height;
                }
                let flows = matches!(art.kind, SmartArtKind::Process | SmartArtKind::Cycle);
                if flows && i + 1 < row.len() {
                    let (a, b) = (bx + box_w + 3.0, bx + box_w + gap - 3.0);
                    self.rule((a, mid.1), (b, mid.1), 1.0, accent);
                    self.rule((b - 3.5, mid.1 - 3.0), (b, mid.1), 1.0, accent);
                    self.rule((b - 3.5, mid.1 + 3.0), (b, mid.1), 1.0, accent);
                }
            }
            if art.kind == SmartArtKind::Cycle && r + 1 == rows.len() {
                // Back to the beginning.
                let (a, b) = (left + box_w / 2.0, left + wide - box_w / 2.0);
                let (low, foot) = (y + height + 8.0, y + height);
                self.rule((b, foot), (b, low), 1.0, accent);
                self.rule((b, low), (a, low), 1.0, accent);
                self.rule((a, low), (a, foot + 1.0), 1.0, accent);
                self.rule((a - 3.0, foot + 4.0), (a, foot + 1.0), 1.0, accent);
                self.rule((a + 3.0, foot + 4.0), (a, foot + 1.0), 1.0, accent);
            }
            self.end_mcid(mc);
            self.down(height + gap);
        }
    }

    fn word_art(&mut self, art: &DocWordArt) {
        let accent = self.words.theme.colors().1;
        let size = f32::from(art.size_pt.clamp(16, 72));
        let color = match art.style {
            WordArtStyle::EditorialSerif => DARK,
            _ => accent,
        };
        let ink = self.plain(size, true, false, color);
        let (_, w) = self.span();
        let lines = self.text(&art.text, ink.clone(), w - 24.0, 1);
        let shadow = self.text(
            &art.text,
            Ink {
                color: [196; 3],
                ..ink
            },
            w - 24.0,
            1,
        );
        let height: f32 = lines.iter().map(|l| l.height).sum::<f32>() + 14.0;
        self.need(height);
        let fig = self.tags.add_elem(
            self.tags.root(),
            StructRole::Figure,
            Some(art.text.trim().to_owned()),
        );
        let mc = self.begin_mcid(StructRole::Figure, fig);
        let (x, w) = self.span();
        let area = [x, self.y, w, height];
        match art.style {
            WordArtStyle::Outline => self.round(area, 6.0, None, Some((accent, 1.2))),
            WordArtStyle::AccentBanner => {
                let edge = (thin(accent, 0.55), 0.8);
                self.round(area, 6.0, Some(thin(accent, 0.16)), Some(edge));
            }
            _ => {}
        }
        let mut y = self.y + 7.0;
        for (line, under) in lines.iter().zip(&shadow) {
            if art.style == WordArtStyle::Shadow {
                self.line(under, x + 13.6, y + 1.8);
            }
            self.line(line, x + 12.0, y);
            y += line.height;
        }
        self.end_mcid(mc);
        self.down(height + 6.0);
    }

    fn control(&mut self, control: &DocFormControl) {
        let label = &control.label;
        let (text, ticked) = match &control.kind {
            FormControlKind::Checkbox { checked } => (label.clone(), Some(*checked)),
            FormControlKind::Dropdown { options, selected } => {
                let chosen = options.get(*selected).map_or("", String::as_str);
                (format!("{label}: {chosen}"), None)
            }
            FormControlKind::DatePicker { iso_date } => (format!("{label}: {iso_date}"), None),
            FormControlKind::TextField { value, .. } => (format!("{label}: {value}"), None),
        };
        let ink = self.plain(self.size_of(0), false, false, DARK);
        let size = ink.size;
        let (_, w) = self.span();
        let shift = if ticked.is_some() { size * 1.4 } else { 0.0 };
        let lines = self.text(&text, ink, w - shift, 0);
        self.need(lines.iter().map(|l| l.height).sum());
        let p_elem = self.tags.add_elem(self.tags.root(), StructRole::P, None);
        let mc = self.begin_mcid(StructRole::P, p_elem);
        let (x, _) = self.span();
        if let (Some(on), Some(line)) = (ticked, lines.first()) {
            let (y, s) = (self.y + line.base - size * 0.8, size * 0.9);
            self.round([x, y, s, s], 2.0, None, Some(([110; 3], 0.8)));
            if on {
                let p = |a: f32, b: f32| (x + s * a, y + s * b);
                self.rule(p(0.22, 0.52), p(0.42, 0.74), 1.2, DARK);
                self.rule(p(0.42, 0.74), p(0.8, 0.26), 1.2, DARK);
            }
        }
        for line in &lines {
            self.line(line, x + shift, self.y);
            self.down(line.height);
        }
        self.end_mcid(mc);
        self.down(self.setup.para_after_pt.clamp(0.0, 36.0) * 0.65);
    }
}

fn number(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[allow(clippy::type_complexity)]
/// A JPEG goes into a PDF as it is: no quality is lost, and the file stays small.
fn jpeg_as_it_is(bytes: &[u8]) -> Option<((u32, u32), Vec<u8>, Option<bool>)> {
    use image::{ExtendedColorType, ImageDecoder as _};
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    let decoder = image::codecs::jpeg::JpegDecoder::new(Cursor::new(bytes)).ok()?;
    let grey = match decoder.original_color_type() {
        ExtendedColorType::L8 => true,
        ExtendedColorType::Rgb8 => false,
        _ => return None,
    };
    Some((decoder.dimensions(), bytes.to_vec(), Some(grey)))
}

/// The paths of a picture made of shapes, in its own coordinates.
fn shapes(group: &usvg::Group, out: &mut String) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => shapes(g, out),
            usvg::Node::Path(path) => {
                let t = path.abs_transform();
                let at = |mut p: Point| {
                    t.map_point(&mut p);
                    p
                };
                let mut last = Point::default();
                for s in path.data().segments() {
                    let _ = match s {
                        PathSegment::MoveTo(p) => {
                            last = at(p);
                            write!(out, "{:.3} {:.3} m ", last.x, last.y)
                        }
                        PathSegment::LineTo(p) => {
                            last = at(p);
                            write!(out, "{:.3} {:.3} l ", last.x, last.y)
                        }
                        PathSegment::QuadTo(c, p) => {
                            let (c, p) = (at(c), at(p));
                            let near = |e: Point| {
                                (e.x + (c.x - e.x) * 2.0 / 3.0, e.y + (c.y - e.y) * 2.0 / 3.0)
                            };
                            let (a, b) = (near(last), near(p));
                            last = p;
                            write!(
                                out,
                                "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c ",
                                a.0, a.1, b.0, b.1, p.x, p.y
                            )
                        }
                        PathSegment::CubicTo(a, b, p) => {
                            let (a, b) = (at(a), at(b));
                            last = at(p);
                            write!(
                                out,
                                "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c ",
                                a.x, a.y, b.x, b.y, last.x, last.y
                            )
                        }
                        PathSegment::Close => write!(out, "h "),
                    };
                }
                let ink = |paint: &usvg::Paint| match paint {
                    usvg::Paint::Color(c) => rgb([c.red, c.green, c.blue]),
                    _ => rgb(DARK),
                };
                match (path.fill(), path.stroke()) {
                    (_, Some(s)) => {
                        let width = s.width().get() * t.get_scale().0;
                        let color = ink(s.paint());
                        // The pen is set before the path is drawn, so the path is kept aside.
                        let start = out.rfind('\n').map_or(0, |i| i + 1);
                        let drawn = out.split_off(start);
                        let _ = writeln!(out, "{color} RG {width:.3} w 1 J 1 j");
                        let _ = writeln!(out, "{drawn}S");
                    }
                    (Some(f), None) => {
                        let start = out.rfind('\n').map_or(0, |i| i + 1);
                        let drawn = out.split_off(start);
                        let _ = writeln!(out, "{} rg", ink(f.paint()));
                        let _ = writeln!(out, "{drawn}f");
                    }
                    _ => out.push_str("n\n"),
                }
            }
            _ => {}
        }
    }
}
