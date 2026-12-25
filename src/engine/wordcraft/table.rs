//! Tables in text documents.

use super::*;

impl DocTable {
    pub fn new(id: u32, r: usize, c: usize) -> Self {
        let r = r.clamp(1, 32);
        let c = c.clamp(1, 12);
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
            caption: format!("Table {id}"),
            style: DocTableStyle::Modern,
            header_row: true,
            banded_rows: true,
            rows,
            col_spans: vec![vec![1u8; c]; r],
            row_spans: vec![vec![1u8; c]; r],
            col_weights: vec![1.0; c],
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

    pub fn add_row(&mut self) {
        let cols = self.col_count().max(1);
        if self.rows.len() < 48 {
            self.rows.push(vec![String::new(); cols]);
            self.col_spans.push(vec![1u8; cols]);
            self.row_spans.push(vec![1u8; cols]);
            self.ensure_grid_invariants();
        }
    }

    pub fn delete_last_row(&mut self) {
        if self.rows.len() > 1 {
            self.rows.pop();
            self.col_spans.pop();
            self.row_spans.pop();
            let nr = self.rows.len();
            for (r, row_spans) in self.row_spans.iter_mut().enumerate() {
                let max_rs = (nr - r) as u8;
                for span in row_spans.iter_mut() {
                    if *span > max_rs {
                        *span = max_rs;
                    }
                }
            }
        }
    }

    pub fn add_col(&mut self) {
        let cols = self.col_count();
        if cols < 12 {
            for (ri, row) in self.rows.iter_mut().enumerate() {
                row.push(if ri == 0 {
                    format!("Column {}", cols + 1)
                } else {
                    String::new()
                });
            }
            self.ensure_grid_invariants();
            for sr in &mut self.col_spans {
                if sr.len() < cols + 1 {
                    sr.push(1);
                }
            }
            for sr in &mut self.row_spans {
                if sr.len() < cols + 1 {
                    sr.push(1);
                }
            }
            if self.col_weights.len() < cols + 1 {
                self.col_weights.push(1.0);
            }
        }
    }

    pub fn delete_last_col(&mut self) {
        let cols = self.col_count();
        if cols > 1 {
            for row in &mut self.rows {
                row.pop();
            }
            for sr in &mut self.col_spans {
                sr.pop();
                for ci in 0..sr.len() {
                    let max_s = (sr.len() - ci) as u8;
                    if sr[ci] > max_s {
                        sr[ci] = max_s;
                    }
                }
            }
            for sr in &mut self.row_spans {
                sr.pop();
            }
            self.col_weights.pop();
        }
    }

    pub fn merge_right(&mut self, row: usize, col: usize) -> bool {
        self.ensure_grid_invariants();
        let cols = self.col_count();
        if row >= self.rows.len() || col >= cols {
            return false;
        }
        let s = self.col_spans[row][col] as usize;
        if s == 0 || col + s >= cols {
            return false;
        }
        let next_col = col + s;
        let next_span = self.col_spans[row][next_col].max(1) as usize;
        let absorbed = std::mem::take(&mut self.rows[row][next_col]);
        if !absorbed.trim().is_empty() {
            if !self.rows[row][col].trim().is_empty() {
                self.rows[row][col].push(' ');
            }
            self.rows[row][col].push_str(absorbed.trim());
        }
        self.col_spans[row][col] = (s + next_span).min(cols - col) as u8;
        self.col_spans[row][next_col..(next_col + next_span).min(cols)].fill(0);
        true
    }

    /// Merges cell `(row, col)` vertically with the cell directly below it (OOXML `vMerge`).
    pub fn merge_down(&mut self, row: usize, col: usize) -> bool {
        self.ensure_grid_invariants();
        let nr = self.rows.len();
        let cols = self.col_count();
        if row >= nr || col >= cols {
            return false;
        }
        let rs = self.row_spans[row][col] as usize;
        if rs == 0 || row + rs >= nr {
            return false;
        }
        let next_row = row + rs;
        let next_rs = self.row_spans[next_row][col].max(1) as usize;
        let absorbed = std::mem::take(&mut self.rows[next_row][col]);
        if !absorbed.trim().is_empty() {
            if !self.rows[row][col].trim().is_empty() {
                self.rows[row][col].push(' ');
            }
            self.rows[row][col].push_str(absorbed.trim());
        }
        self.row_spans[row][col] = (rs + next_rs).min(nr - row) as u8;
        for row_spans in self
            .row_spans
            .iter_mut()
            .take((next_row + next_rs).min(nr))
            .skip(next_row)
        {
            row_spans[col] = 0;
        }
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
