//! Tables in text documents.

use super::*;

impl WordDocumentData {
    pub fn table_words(&self) -> usize {
        let tables = self.blocks.iter().filter_map(|b| match b {
            DocBlock::Table(t) => Some(t),
            _ => None,
        });
        let cells = tables.flat_map(|t| t.rows.iter().flatten());
        cells.map(|c| c.split_whitespace().count()).sum()
    }

    /// What is written in the cells, which the flat text of a document leaves out.
    pub fn table_text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            let DocBlock::Table(table) = block else {
                continue;
            };
            for row in &table.rows {
                for cell in row.iter().filter(|c| !c.trim().is_empty()) {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\t');
                    }
                    out.push_str(cell);
                }
                out.push('\n');
            }
        }
        out
    }
}

impl DocTable {
    pub fn new(id: u32, r: usize, c: usize) -> Self {
        let r = r.clamp(1, 512);
        let c = c.clamp(1, 63);
        let mut rows = Vec::with_capacity(r);
        for ri in 0..r {
            let mut row = Vec::with_capacity(c);
            for ci in 0..c {
                row.push(if ri == 0 {
                    format!("Column {}", ci + 1)
                } else {
                    String::new()
                });
            }
            rows.push(row);
        }
        Self {
            id,
            caption: String::new(),
            style: DocTableStyle::Modern,
            header_row: true,
            banded_rows: true,
            rows,
            col_spans: vec![vec![1u8; c]; r],
            row_spans: vec![vec![1u8; c]; r],
            col_weights: vec![1.0; c],
            looks: Vec::new(),
        }
    }

    pub fn col_count(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    pub fn ensure_grid_invariants(&mut self) {
        let cols = self.col_count().max(1);
        if self.col_weights.len() != cols {
            self.col_weights.resize(cols, 1.0);
        }
        for w in &mut self.col_weights {
            if !w.is_finite() || *w < 0.35 {
                *w = 0.35;
            } else if *w > 4.0 {
                *w = 4.0;
            }
        }
        if self.col_spans.len() != self.rows.len() {
            self.col_spans
                .resize_with(self.rows.len(), || vec![1u8; cols]);
        }
        for sr in &mut self.col_spans {
            if sr.len() != cols {
                sr.resize(cols, 1);
            }
        }
        if self.row_spans.len() != self.rows.len() {
            self.row_spans
                .resize_with(self.rows.len(), || vec![1u8; cols]);
        }
        for sr in &mut self.row_spans {
            if sr.len() != cols {
                sr.resize(cols, 1);
            }
        }
    }

    #[inline]
    pub fn span_at(&self, row: usize, col: usize) -> u8 {
        self.col_spans
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .unwrap_or(1)
    }

    #[inline]
    pub fn row_span_at(&self, row: usize, col: usize) -> u8 {
        self.row_spans
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .unwrap_or(1)
    }

    pub fn look(&self, row: usize, col: usize) -> CellLook {
        let row = self.looks.get(row);
        row.and_then(|r| r.get(col)).cloned().unwrap_or_default()
    }

    /// Changes how the cells of an area look, from corner to corner.
    pub fn restyle(
        &mut self,
        a: (usize, usize),
        b: (usize, usize),
        mut change: impl FnMut(&mut CellLook),
    ) {
        let (rows, cols) = (self.rows.len(), self.col_count());
        for r in a.0.min(b.0)..=a.0.max(b.0).min(rows.saturating_sub(1)) {
            for c in a.1.min(b.1)..=a.1.max(b.1).min(cols.saturating_sub(1)) {
                if self.looks.len() <= r {
                    self.looks.resize_with(r + 1, Vec::new);
                }
                let row = &mut self.looks[r];
                if row.len() <= c {
                    row.resize(c + 1, CellLook::default());
                }
                let cell = &mut row[c];
                let runs = std::mem::take(&mut cell.runs);
                if let Some(first) = runs.first() {
                    cell.style = first.1;
                }
                change(cell);
                if !runs.is_empty() {
                    let len = self.rows[r].get(c).map_or(0, |t| t.chars().count());
                    let mut letters = decode_runs(&runs, len);
                    for style in &mut letters {
                        let mut one = CellLook {
                            style: *style,
                            ..Default::default()
                        };
                        change(&mut one);
                        *style = one.style;
                    }
                    cell.runs = encode_runs(&letters);
                }
            }
        }
        if self
            .looks
            .iter()
            .flatten()
            .all(|l| *l == CellLook::default())
        {
            self.looks.clear();
        }
    }

    /// How each letter of a cell looks.
    pub fn cell_letters(&self, row: usize, col: usize) -> Vec<CharStyle> {
        let look = self.look(row, col);
        let text = self.rows.get(row).and_then(|r| r.get(col));
        let len = text.map_or(0, |t| t.chars().count());
        if look.runs.is_empty() {
            vec![look.style; len]
        } else {
            decode_runs(&look.runs, len)
        }
    }

    pub fn set_cell_letters(&mut self, row: usize, col: usize, letters: &[CharStyle]) {
        let Some(&first) = letters.first() else {
            return;
        };
        let mixed = letters.iter().any(|l| *l != first);
        // Written past `restyle`, which would give every letter the same change.
        self.restyle((row, col), (row, col), |_| {});
        let mut look = self.look(row, col);
        look.style = first;
        look.runs = if mixed {
            encode_runs(letters)
        } else {
            Vec::new()
        };
        if self.looks.len() <= row {
            self.looks.resize_with(row + 1, Vec::new);
        }
        if self.looks[row].len() <= col {
            self.looks[row].resize(col + 1, CellLook::default());
        }
        self.looks[row][col] = look;
    }

    /// Makes the looks of the letters follow what was typed into a cell that read `before`.
    pub fn typed(&mut self, row: usize, col: usize, before: &str) {
        let mut look = self.look(row, col);
        if look.runs.is_empty() {
            return;
        }
        let old = decode_runs(&look.runs, before.chars().count());
        let letters = follow(before, &old, &self.rows[row][col]);
        look.runs = encode_runs(&letters);
        self.looks[row][col] = look;
    }

    /// An empty row before `at`, which looks as the one above it. A cell that reaches over the place
    /// grows with it.
    pub fn insert_row(&mut self, at: usize) {
        self.ensure_grid_invariants();
        let (rows, cols) = (self.rows.len(), self.col_count().max(1));
        if rows >= 512 {
            return;
        }
        let at = at.min(rows);
        let (mut wide, mut deep) = (vec![1u8; cols], vec![1u8; cols]);
        for c in 0..cols {
            if at < rows && self.row_spans[at][c] == 0 {
                (wide[c], deep[c]) = (self.col_spans[at][c], 0);
                let top = (0..at).rev().find(|r| self.row_spans[*r][c] > 0);
                if let Some(top) = top {
                    self.row_spans[top][c] = self.row_spans[top][c].saturating_add(1);
                }
            }
        }
        self.rows.insert(at, vec![String::new(); cols]);
        self.col_spans.insert(at, wide);
        self.row_spans.insert(at, deep);
        if at <= self.looks.len() && !self.looks.is_empty() {
            // The head is one of a kind.
            let like = at.checked_sub(1).filter(|r| *r > 0 || !self.header_row);
            let row = like.and_then(|r| self.looks.get(r)).cloned();
            self.looks.insert(at, row.unwrap_or_default());
        }
    }

    pub fn delete_row(&mut self, at: usize) {
        self.ensure_grid_invariants();
        let rows = self.rows.len();
        if rows <= 1 || at >= rows {
            return;
        }
        for c in 0..self.col_count() {
            let deep = self.row_spans[at][c];
            if deep == 0 {
                let top = (0..at).rev().find(|r| self.row_spans[*r][c] > 0);
                if let Some(top) = top {
                    self.row_spans[top][c] = self.row_spans[top][c].saturating_sub(1).max(1);
                }
            } else if deep > 1 && at + 1 < rows {
                // The next row takes over what the cell held together.
                self.row_spans[at + 1][c] = deep - 1;
                self.col_spans[at + 1][c] = self.col_spans[at][c];
                self.rows[at + 1][c] = std::mem::take(&mut self.rows[at][c]);
            }
        }
        self.rows.remove(at);
        self.col_spans.remove(at);
        self.row_spans.remove(at);
        if at < self.looks.len() {
            self.looks.remove(at);
        }
    }

    /// An empty column before `at`.
    pub fn insert_col(&mut self, at: usize) {
        self.ensure_grid_invariants();
        let cols = self.col_count();
        if cols >= 63 {
            return;
        }
        let at = at.min(cols);
        for r in 0..self.rows.len() {
            let inside = at < cols && self.col_spans[r][at] == 0;
            if inside && let Some(first) = (0..at).rev().find(|c| self.col_spans[r][*c] > 0) {
                self.col_spans[r][first] = self.col_spans[r][first].saturating_add(1);
            }
            let deep = if inside { self.row_spans[r][at] } else { 1 };
            self.rows[r].insert(at, String::new());
            self.col_spans[r].insert(at, u8::from(!inside));
            self.row_spans[r].insert(at, deep);
            if let Some(look) = self.looks.get_mut(r)
                && at < look.len()
            {
                let like = at
                    .checked_sub(1)
                    .map(|c| look[c].clone())
                    .unwrap_or_default();
                look.insert(at, like);
            }
        }
        self.col_weights.insert(at, 1.0);
    }

    pub fn delete_col(&mut self, at: usize) {
        self.ensure_grid_invariants();
        let cols = self.col_count();
        if cols <= 1 || at >= cols {
            return;
        }
        for r in 0..self.rows.len() {
            let wide = self.col_spans[r][at];
            if wide == 0 {
                if let Some(first) = (0..at).rev().find(|c| self.col_spans[r][*c] > 0) {
                    let span = &mut self.col_spans[r][first];
                    *span = span.saturating_sub(1).max(1);
                }
            } else if wide > 1 && at + 1 < cols {
                self.col_spans[r][at + 1] = wide - 1;
                self.row_spans[r][at + 1] = self.row_spans[r][at];
                self.rows[r][at + 1] = std::mem::take(&mut self.rows[r][at]);
            }
            self.rows[r].remove(at);
            self.col_spans[r].remove(at);
            self.row_spans[r].remove(at);
            if let Some(look) = self.looks.get_mut(r)
                && at < look.len()
            {
                look.remove(at);
            }
        }
        self.col_weights.remove(at);
    }

    /// Puts the rows below the head in the order of a column: numbers by size, words by letter and
    /// empty cells last. A table with cells over several rows stays as it is.
    pub fn sort_by(&mut self, col: usize, down: bool) -> bool {
        self.ensure_grid_invariants();
        let from = usize::from(self.header_row);
        let merged = self.row_spans.iter().flatten().any(|s| *s != 1);
        if merged || col >= self.col_count() || self.rows.len() < from + 2 {
            return false;
        }
        let key = |r: usize| {
            let text = self.display_cell(r, col).trim().to_lowercase();
            (text.is_empty(), parse_cell_f64(&text), text)
        };
        let keys: Vec<_> = (0..self.rows.len()).map(key).collect();
        let mut order: Vec<usize> = (from..self.rows.len()).collect();
        order.sort_by(|a, b| {
            let (a, b) = (&keys[*a], &keys[*b]);
            let by = match (a.1, b.1) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.2.cmp(&b.2),
            };
            a.0.cmp(&b.0).then(if down { by.reverse() } else { by })
        });
        let changed = order.iter().enumerate().any(|(i, r)| i + from != *r);
        let all: Vec<usize> = (0..from).chain(order).collect();
        let looks = !self.looks.is_empty();
        if looks {
            self.looks.resize_with(self.rows.len(), Vec::new);
        }
        self.rows = all.iter().map(|r| self.rows[*r].clone()).collect();
        self.col_spans = all.iter().map(|r| self.col_spans[*r].clone()).collect();
        if looks {
            self.looks = all.iter().map(|r| self.looks[*r].clone()).collect();
        }
        changed
    }

    /// Lines of text as a table: columns part at tabs, else at semicolons, else at commas.
    pub fn from_text(id: u32, text: &str) -> Self {
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let all = |c: char| lines.iter().all(|l| l.contains(c));
        let at = ['\t', ';', ','].into_iter().find(|c| all(*c));
        let cut = |l: &&str| -> Vec<String> {
            match at {
                Some(c) => l.split(c).map(|s| s.trim().to_owned()).collect(),
                None => vec![l.trim().to_owned()],
            }
        };
        let mut rows: Vec<Vec<String>> = lines.iter().map(cut).collect();
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).min(63);
        rows.truncate(512);
        rows.iter_mut().for_each(|r| r.resize(cols, String::new()));
        let mut table = Self::new(id, rows.len(), cols);
        if !rows.is_empty() {
            table.rows = rows;
        }
        table
    }

    /// The table as lines of text with tabs between the columns.
    pub fn to_text(&self) -> String {
        let row = |r: usize| {
            let cells = (0..self.col_count()).filter(|c| self.span_at(r, *c) > 0);
            let cells = cells.map(|c| self.display_cell(r, c).replace('\n', " "));
            cells.collect::<Vec<_>>().join("\t")
        };
        let rows: Vec<String> = (0..self.rows.len()).map(row).collect();
        rows.join("\n")
    }

    /// Makes one cell of an area. Its words stand one after the other.
    pub fn merge_area(&mut self, a: (usize, usize), b: (usize, usize)) -> bool {
        self.ensure_grid_invariants();
        let ((r0, r1), (c0, c1)) = ((a.0.min(b.0), a.0.max(b.0)), (a.1.min(b.1), a.1.max(b.1)));
        if (r0, c0) == (r1, c1) || r1 >= self.rows.len() || c1 >= self.col_count() {
            return false;
        }
        // Cells that reach out of the area cannot become part of it.
        for r in 0..self.rows.len() {
            for c in 0..self.col_count() {
                let (wide, deep) = (self.span_at(r, c), self.row_span_at(r, c));
                if wide == 0 || deep == 0 {
                    continue;
                }
                let (re, ce) = (r + usize::from(deep) - 1, c + usize::from(wide) - 1);
                let meets = r <= r1 && re >= r0 && c <= c1 && ce >= c0;
                let fits = r >= r0 && re <= r1 && c >= c0 && ce <= c1;
                if meets && !fits {
                    return false;
                }
            }
        }
        let mut words = Vec::new();
        for r in r0..=r1 {
            for c in c0..=c1 {
                let text = std::mem::take(&mut self.rows[r][c]);
                if !text.trim().is_empty() {
                    words.push(text.trim().to_owned());
                }
                self.col_spans[r][c] = u8::from(c == c0);
                self.row_spans[r][c] = u8::from(r == r0);
            }
            self.col_spans[r][c0] = (c1 - c0 + 1) as u8;
        }
        self.row_spans[r0][c0] = (r1 - r0 + 1).min(255) as u8;
        self.rows[r0][c0] = words.join(" ");
        true
    }

    pub fn split_cell(&mut self, row: usize, col: usize) -> bool {
        self.ensure_grid_invariants();
        let nr = self.rows.len();
        let cols = self.col_count();
        if row >= nr || col >= cols {
            return false;
        }
        let cs = self.col_spans[row][col] as usize;
        let rs = self.row_spans[row][col] as usize;
        if cs <= 1 && rs <= 1 {
            return false;
        }
        for r in row..(row + rs.max(1)).min(nr) {
            for c in col..(col + cs.max(1)).min(cols) {
                self.col_spans[r][c] = 1;
                self.row_spans[r][c] = 1;
            }
        }
        true
    }

    pub fn adjust_col_weight(&mut self, col: usize, delta: f32) {
        self.ensure_grid_invariants();
        if let Some(w) = self.col_weights.get_mut(col) {
            *w = (*w + delta).clamp(0.4, 3.5);
        }
    }

    pub fn display_cell(&self, row: usize, col: usize) -> String {
        let raw = self
            .rows
            .get(row)
            .and_then(|r| r.get(col))
            .map(String::as_str)
            .unwrap_or("");
        let trimmed = raw.trim();
        let Some(expr) = trimmed.strip_prefix('=') else {
            return raw.to_owned();
        };
        match self.eval_formula(expr.trim(), row, col, 0) {
            Some(v) => format_number(v),
            None => raw.to_owned(),
        }
    }

    pub(super) fn cell_num(&self, row: usize, col: usize, depth: u8) -> Option<f64> {
        if depth > 6 {
            return None;
        }
        let raw = self.rows.get(row)?.get(col)?.trim();
        if let Some(expr) = raw.strip_prefix('=') {
            self.eval_formula(expr.trim(), row, col, depth + 1)
        } else {
            parse_cell_f64(raw)
        }
    }

    pub(super) fn eval_formula(
        &self,
        expr: &str,
        row: usize,
        col: usize,
        depth: u8,
    ) -> Option<f64> {
        let up = expr.to_ascii_uppercase();
        if let Some(open) = up.find('(')
            && up.ends_with(')')
        {
            let func = up[..open].trim();
            let arg = up[open + 1..up.len() - 1].trim();
            let vals: Vec<f64> = match arg {
                "ABOVE" => (0..row)
                    .filter_map(|r| self.cell_num(r, col, depth))
                    .collect(),
                "LEFT" => (0..col)
                    .filter_map(|c| self.cell_num(row, c, depth))
                    .collect(),
                "RIGHT" => ((col + 1)..self.col_count())
                    .filter_map(|c| self.cell_num(row, c, depth))
                    .collect(),
                "BELOW" => ((row + 1)..self.rows.len())
                    .filter_map(|r| self.cell_num(r, col, depth))
                    .collect(),
                range if range.contains(':') => {
                    let (a, b) = range.split_once(':')?;
                    let (r0, c0) = parse_a1(a.trim())?;
                    let (r1, c1) = parse_a1(b.trim())?;
                    let mut v = Vec::new();
                    for r in r0.min(r1)..=r0.max(r1) {
                        for c in c0.min(c1)..=c0.max(c1) {
                            if let Some(n) = self.cell_num(r, c, depth) {
                                v.push(n);
                            }
                        }
                    }
                    v
                }
                _ => arg
                    .split(',')
                    .filter_map(|tok| self.eval_atom(tok.trim(), depth))
                    .collect(),
            };
            return match func {
                "SUM" => Some(vals.iter().sum()),
                "AVERAGE" | "AVG" => {
                    (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
                }
                "COUNT" => Some(vals.len() as f64),
                "MIN" => vals.into_iter().reduce(f64::min),
                "MAX" => vals.into_iter().reduce(f64::max),
                "PRODUCT" => (!vals.is_empty()).then(|| vals.iter().product()),
                _ => None,
            };
        }
        for op in ['+', '-', '*', '/'] {
            if let Some(pos) = up.rfind(op)
                && pos > 0
            {
                let lhs = self.eval_atom(up[..pos].trim(), depth)?;
                let rhs = self.eval_atom(up[pos + 1..].trim(), depth)?;
                return match op {
                    '+' => Some(lhs + rhs),
                    '-' => Some(lhs - rhs),
                    '*' => Some(lhs * rhs),
                    '/' => (rhs.abs() > 1e-12).then_some(lhs / rhs),
                    _ => None,
                };
            }
        }
        self.eval_atom(&up, depth)
    }

    pub(super) fn eval_atom(&self, tok: &str, depth: u8) -> Option<f64> {
        if let Some((r, c)) = parse_a1(tok) {
            self.cell_num(r, c, depth)
        } else {
            parse_cell_f64(tok)
        }
    }
}

pub(super) fn parse_cell_f64(raw: &str) -> Option<f64> {
    let clean = raw
        .trim()
        .trim_start_matches(['$', '€', '£', 'C', 'H', 'F', ' '])
        .trim_end_matches('%');
    if clean.is_empty() {
        return None;
    }
    if clean.contains(',') && !clean.contains('.') {
        clean.replace(',', ".").parse::<f64>().ok()
    } else {
        clean.replace([',', '\'', ' '], "").parse::<f64>().ok()
    }
}

pub(super) fn parse_a1(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let split = bytes.iter().position(|b| b.is_ascii_digit())?;
    if split == 0 || split >= bytes.len() {
        return None;
    }
    let mut col = 0usize;
    for &b in &bytes[..split] {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        let digit = (b.to_ascii_uppercase() - b'A') as usize + 1;
        col = col.checked_mul(26)?.checked_add(digit)?;
    }
    let row = s[split..].parse::<usize>().ok()?;
    if row == 0 || col == 0 {
        return None;
    }
    Some((row - 1, col - 1))
}

pub(super) fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e12 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

// ============================================================================
// 4. Native Charts, Form Content Controls, Image Wrap & Unified `DocBlock`
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageWrap {
    #[default]
    Inline,
    FloatLeft,
    FloatRight,
}

impl ImageWrap {
    pub const ALL: [Self; 3] = [Self::Inline, Self::FloatLeft, Self::FloatRight];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Inline => "Inline",
            Self::FloatLeft => "Float Left",
            Self::FloatRight => "Float Right",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartKind {
    #[default]
    Bar,
    Line,
    Pie,
}

impl ChartKind {
    pub const ALL: [Self; 3] = [Self::Bar, Self::Line, Self::Pie];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Line => "Line",
            Self::Pie => "Pie",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocChart {
    pub id: u32,
    pub kind: ChartKind,
    pub title: String,
    pub categories: Vec<String>,
    pub values: Vec<f64>,
}

impl Default for DocChart {
    fn default() -> Self {
        Self::sample(1)
    }
}

impl DocChart {
    pub fn sample(id: u32) -> Self {
        Self {
            id,
            kind: ChartKind::Bar,
            title: "Quarterly Performance".to_owned(),
            categories: vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()],
            values: vec![42.0, 68.0, 54.0, 89.0],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormControlKind {
    Checkbox {
        checked: bool,
    },
    Dropdown {
        options: Vec<String>,
        selected: usize,
    },
    DatePicker {
        iso_date: String,
    },
    TextField {
        value: String,
        placeholder: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocFormControl {
    pub id: u32,
    pub label: String,
    pub kind: FormControlKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DocEmbeddedKind {
    Image {
        asset_key: String,
        width_pct: f32,
        caption: String,
    },
    Equation {
        latex: String,
        caption: String,
        numbered: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocEmbeddedObject {
    pub id: u32,
    pub kind: DocEmbeddedKind,
}

/// First-class unified Block-Flow node. Every paragraph carries its own per-character `AttrRuns`!
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmartArtKind {
    #[default]
    Process,
    Cycle,
    Hierarchy,
    Matrix,
}

impl SmartArtKind {
    pub const ALL: [Self; 4] = [Self::Process, Self::Cycle, Self::Hierarchy, Self::Matrix];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Process => "Process",
            Self::Cycle => "Cycle",
            Self::Hierarchy => "Hierarchy",
            Self::Matrix => "Matrix",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocSmartArt {
    pub id: u32,
    pub kind: SmartArtKind,
    pub title: String,
    pub nodes: Vec<String>,
}

impl Default for DocSmartArt {
    fn default() -> Self {
        Self::sample(1)
    }
}

impl DocSmartArt {
    pub fn sample(id: u32) -> Self {
        Self {
            id,
            kind: SmartArtKind::Process,
            title: "Workflow".to_owned(),
            nodes: vec![
                "Research".into(),
                "Draft".into(),
                "Review".into(),
                "Publish".into(),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordArtStyle {
    #[default]
    Shadow,
    Outline,
    AccentBanner,
    EditorialSerif,
}

impl WordArtStyle {
    pub const ALL: [Self; 4] = [
        Self::Shadow,
        Self::Outline,
        Self::AccentBanner,
        Self::EditorialSerif,
    ];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Shadow => "Shadow",
            Self::Outline => "Outline",
            Self::AccentBanner => "Banner",
            Self::EditorialSerif => "Editorial",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocWordArt {
    pub id: u32,
    pub text: String,
    pub style: WordArtStyle,
    pub size_pt: u8,
}

impl Default for DocWordArt {
    fn default() -> Self {
        Self::sample(1)
    }
}

impl DocWordArt {
    pub fn sample(id: u32) -> Self {
        Self {
            id,
            text: "Executive Summary".to_owned(),
            style: WordArtStyle::Shadow,
            size_pt: 28,
        }
    }
}

/// Character-level cross-paragraph selection spanning from `(anchor_block, anchor_char)`
/// to `(focus_block, focus_char)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrossBlockSelection {
    pub anchor_block: usize,
    pub anchor_char: usize,
    pub focus_block: usize,
    pub focus_char: usize,
}

/// The looks for `now`, given those of the letters of `before`: what was added looks like the
/// letter in front of it.
pub fn follow(before: &str, letters: &[CharStyle], now: &str) -> Vec<CharStyle> {
    let old: Vec<char> = before.chars().collect();
    let new: Vec<char> = now.chars().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev());
    let tail = tail.take(room).take_while(|(a, b)| a == b).count();
    let like = letters
        .get(head.saturating_sub(1))
        .copied()
        .unwrap_or_default();
    let mut out = letters[..head.min(letters.len())].to_vec();
    out.resize(new.len() - tail, like);
    out.extend_from_slice(&letters[letters.len().saturating_sub(tail)..]);
    out.resize(new.len(), like);
    out
}

#[cfg(test)]
mod looks_tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> DocTable {
        let mut t = DocTable::new(1, rows.len(), rows[0].len());
        t.rows = rows
            .iter()
            .map(|r| r.iter().map(|s| (*s).to_owned()).collect())
            .collect();
        t
    }

    #[test]
    fn rows_and_columns_come_and_go_where_the_reader_is() {
        let mut t = table(&[&["a", "b"], &["1", "2"], &["3", "4"]]);
        t.restyle((1, 1), (1, 1), |l| l.fill = 7);
        assert!(t.merge_area((1, 0), (2, 0)));
        t.insert_row(2);
        assert_eq!((t.rows.len(), t.row_span_at(1, 0)), (4, 3));
        assert_eq!((t.row_span_at(2, 0), t.row_span_at(2, 1)), (0, 1));
        assert_eq!(t.look(2, 1).fill, 7, "looks as the row above");
        t.delete_row(1);
        assert_eq!(t.rows[1][0], "1 3", "the next row keeps the words");
        assert_eq!(t.row_span_at(1, 0), 2);
        t.insert_col(1);
        assert_eq!(t.rows[0], ["a", "", "b"]);
        t.delete_col(0);
        assert_eq!(t.col_count(), 2);
        t.ensure_grid_invariants();
        assert!(t.rows.iter().all(|r| r.len() == 2));
    }

    #[test]
    fn a_table_is_sorted_by_size_and_by_letter() {
        let mut t = table(&[&["n", "w"], &["10", "b"], &["9", "C"], &["", "a"]]);
        t.restyle((1, 0), (1, 1), |l| l.align = 2);
        assert!(t.sort_by(0, false));
        let first = |t: &DocTable| t.rows.iter().map(|r| r[0].clone()).collect::<Vec<_>>();
        assert_eq!(first(&t), ["n", "9", "10", ""]);
        assert_eq!(t.look(2, 1).align, 2, "a look goes with its row");
        assert!(t.sort_by(1, false));
        assert_eq!(first(&t), ["n", "", "10", "9"]);
        assert!(t.merge_area((1, 0), (2, 0)));
        assert!(!t.sort_by(0, true));
    }

    #[test]
    fn only_whole_cells_are_merged() {
        let mut t = table(&[&["a", "b", "c"], &["d", "e", "f"], &["g", "h", "i"]]);
        assert!(t.merge_area((1, 1), (0, 0)));
        assert_eq!(t.rows[0][0], "a b d e");
        assert_eq!((t.span_at(0, 0), t.row_span_at(0, 0)), (2, 2));
        assert!(!t.merge_area((1, 1), (2, 2)), "would cut the merged cell");
        assert!(t.split_cell(0, 0));
        assert!(t.merge_area((1, 1), (2, 2)));
    }

    #[test]
    fn text_becomes_a_table_and_text_again() {
        let t = DocTable::from_text(1, "a;b,c\n1;2\n\n3;4;5");
        assert_eq!((t.rows.len(), t.col_count()), (3, 3));
        assert_eq!(t.rows[0][1], "b,c");
        assert_eq!(t.to_text(), "a\tb,c\t\n1\t2\t\n3\t4\t5");
    }
}
