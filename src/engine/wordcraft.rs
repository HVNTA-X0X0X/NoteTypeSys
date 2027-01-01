//! Unified Pure-Rust WordCraft / MS Word 2026 Block-Flow Rich Document Engine for NoteTypeSys v0.7.
//!
//! Zero new external crate dependencies, single-pass low-allocation algorithms, full `.notesysnote`
//! persistence via [`WordDocumentData`], unified rich `Vec<DocBlock>` flow, automatic overflow
//! pagination with keep-with-next & page-bottom footnotes, OMML math export, native Vector PDF 1.4
//! with embedded raster images & vector charts, and OpenDocument Text (`.odt`) export.

#[path = "wordcraft/changes.rs"]
mod changes;
#[path = "wordcraft/floating.rs"]
mod floating;
pub use floating::*;
#[path = "wordcraft/lists.rs"]
mod lists;
#[path = "wordcraft/odt.rs"]
mod odt;
#[path = "wordcraft/pdf_export.rs"]
mod pdf_export;
#[path = "wordcraft/pieces.rs"]
mod pieces;
#[path = "wordcraft/review.rs"]
mod review;
#[path = "wordcraft/table.rs"]
mod table;

pub(crate) use lists::*;
pub(crate) use odt::*;
pub(crate) use pdf_export::*;
pub(crate) use pieces::*;
pub(crate) use review::*;
pub(crate) use table::*;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::engine::pagesetup::PageSetup;
use crate::engine::richtext::{
    AttrRuns, BOLD, CharStyle, FlowMeta, ITALIC, STRIKE, UNDERLINE, char_len, decode_runs,
    encode_runs, u32_rgb,
};
use crate::model::archive::NotebookAssets;

// ============================================================================
// 1. AutoFormat-as-you-type (Smart Quotes, Dashes, Ellipses, Symbols)
// ============================================================================

#[inline]
pub fn smart_quote(prev: Option<char>, c: char) -> Option<&'static str> {
    let opening = prev.is_none_or(|p| {
        p.is_whitespace()
            || "([{<\u{2014}\u{2013}\u{00AB}\u{2039}\u{201E}\u{201A}".contains(p)
            || (c == '"' && p == '\u{2018}')
            || (c == '\'' && p == '\u{201C}')
    });
    match c {
        '"' => Some(if opening { "\u{201C}" } else { "\u{201D}" }),
        '\'' => Some(if opening { "\u{2018}" } else { "\u{2019}" }),
        _ => None,
    }
}

pub fn apply_autoformat_pass(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut changed = false;
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut in_code = false;

    while i < n {
        if bytes[i] == b'`' {
            in_code = !in_code;
            out.push('`');
            i += 1;
            continue;
        }
        if !in_code {
            let rest = &text[i..];
            if rest.starts_with("---") {
                out.push('\u{2014}');
                i += 3;
                changed = true;
                continue;
            }
            if rest.starts_with("--") {
                out.push('\u{2013}');
                i += 2;
                changed = true;
                continue;
            }
            if rest.starts_with("...") {
                out.push('\u{2026}');
                i += 3;
                changed = true;
                continue;
            }
            if rest.starts_with("(c)") || rest.starts_with("(C)") {
                out.push('\u{00A9}');
                i += 3;
                changed = true;
                continue;
            }
            if rest.starts_with("(r)") || rest.starts_with("(R)") {
                out.push('\u{00AE}');
                i += 3;
                changed = true;
                continue;
            }
            if rest.starts_with("(tm)") || rest.starts_with("(TM)") {
                out.push('\u{2122}');
                i += 4;
                changed = true;
                continue;
            }
            if rest.starts_with("->") {
                out.push('\u{2192}');
                i += 2;
                changed = true;
                continue;
            }
            if rest.starts_with("<-") {
                out.push('\u{2190}');
                i += 2;
                changed = true;
                continue;
            }
            let Some(ch) = rest.chars().next() else {
                break;
            };
            if ch == '"' || ch == '\'' {
                let prev = out.chars().next_back();
                if let Some(q) = smart_quote(prev, ch) {
                    out.push_str(q);
                    i += ch.len_utf8();
                    changed = true;
                    continue;
                }
            }
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    changed.then_some(out)
}

// ============================================================================
// 2. Per-Paragraph Properties + Custom Tab Stops with Leaders
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabLeader {
    #[default]
    None,
    Dots,
    Dashes,
    Underscore,
}

impl TabLeader {
    pub const ALL: [Self; 4] = [Self::None, Self::Dots, Self::Dashes, Self::Underscore];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Dots => "Dots (…)",
            Self::Dashes => "Dashes (—)",
            Self::Underscore => "Line (_)",
        }
    }
    #[inline]
    pub const fn ooxml_val(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dots => "dot",
            Self::Dashes => "hyphen",
            Self::Underscore => "underscore",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabStop {
    pub pos_mm: f32,
    /// 0 Left, 1 Center, 2 Right, 3 Decimal.
    pub align: u8,
    pub leader: TabLeader,
}

impl Default for TabStop {
    fn default() -> Self {
        Self {
            pos_mm: 140.0,
            align: 2,
            leader: TabLeader::Dots,
        }
    }
}

impl TabStop {
    #[inline]
    pub const fn align_label(align: u8) -> &'static str {
        match align {
            1 => "Center",
            2 => "Right",
            3 => "Decimal",
            _ => "Left",
        }
    }
    #[inline]
    pub const fn ooxml_align(align: u8) -> &'static str {
        match align {
            1 => "center",
            2 => "right",
            3 => "decimal",
            _ => "left",
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParaProps {
    /// None = inherit document alignment; Some(0..=3) = Left, Center, Right, Justify.
    pub align: Option<u8>,
    pub space_before_pt: f32,
    pub space_after_pt: Option<f32>,
    pub indent_left_mm: f32,
    pub indent_right_mm: f32,
    pub first_line_mm: f32,
    pub keep_with_next: bool,
    pub page_break_before: bool,
    pub quote_bar: bool,
    /// Paragraph background as packed RGB, 0 = none.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub shade: u32,
    /// Border sides: 1 top, 2 bottom, 4 left, 8 right.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub borders: u8,
    /// Heading level: 0 = Body/Normal, 1..=3 = Heading 1..3, 4 = Title, 5 = Code.
    pub heading_level: u8,
    /// How far lines are apart; `None` is what the document has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tab_stops: Vec<TabStop>,
    /// Optional named custom or modified style id (`word_data.own_styles`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_id: Option<String>,
}

// ============================================================================
// 3. Structured Editable Grid Tables (H + V Merge/Split, Column Weights, Formulas)
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocTableStyle {
    #[default]
    Modern,
    Grid,
    Minimal,
    Accent,
    /// Lines between the rows only.
    Lines,
    /// A head in the accent colour with white letters.
    Bold,
    /// No lines at all, for laying things out side by side.
    Plain,
}

impl DocTableStyle {
    pub const ALL: [Self; 7] = [
        Self::Modern,
        Self::Grid,
        Self::Minimal,
        Self::Accent,
        Self::Lines,
        Self::Bold,
        Self::Plain,
    ];

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Modern => "Modern",
            Self::Grid => "Grid",
            Self::Minimal => "Minimal",
            Self::Accent => "Accent",
            Self::Lines => "Lines",
            Self::Bold => "Bold",
            Self::Plain => "Plain",
        }
    }
}

/// How a cell looks where it differs from the rest of its table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CellLook {
    /// How each letter looks, where they differ; empty where all look like `style`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runs: crate::engine::richtext::AttrRuns,
    pub style: CharStyle,
    /// 0 = the table's, else 0xFF000000 | rgb.
    pub fill: u32,
    /// 0 left, 1 centre, 2 right.
    pub align: u8,
    /// 0 top, 1 middle, 2 bottom.
    pub valign: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocTable {
    pub id: u32,
    pub caption: String,
    pub style: DocTableStyle,
    pub header_row: bool,
    pub banded_rows: bool,
    pub rows: Vec<Vec<String>>,
    /// Horizontal OOXML `gridSpan` per cell: `0` = covered by left neighbor, `1` = normal, `2..` = merged.
    pub col_spans: Vec<Vec<u8>>,
    /// Vertical OOXML `vMerge` per cell: `0` = covered by upper neighbor (`Continue`), `1` = normal, `2..` = `Restart` spanning N rows.
    pub row_spans: Vec<Vec<u8>>,
    /// Proportional column width weights.
    pub col_weights: Vec<f32>,
    /// How single cells look; short or empty where nothing was changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<Vec<CellLook>>,
}

impl Default for DocTable {
    fn default() -> Self {
        Self::new(1, 3, 3)
    }
}

impl CrossBlockSelection {
    #[inline]
    pub fn ordered(self) -> ((usize, usize), (usize, usize)) {
        let a = (self.anchor_block, self.anchor_char);
        let b = (self.focus_block, self.focus_char);
        if a <= b { (a, b) } else { (b, a) }
    }

    #[inline]
    pub fn spans_multiple_blocks(self) -> bool {
        self.anchor_block != self.focus_block
    }

    /// Extracts the exact character-level substring across all spanned blocks.
    pub fn extract_text(self, blocks: &[DocBlock]) -> String {
        let ((b0, c0), (b1, c1)) = self.ordered();
        let mut out = String::new();
        for bi in b0..=b1.min(blocks.len().saturating_sub(1)) {
            if bi > b0 {
                out.push('\n');
            }
            if let Some(DocBlock::Paragraph { text, .. }) = blocks.get(bi) {
                let len = char_len(text);
                let s = if bi == b0 { c0.min(len) } else { 0 };
                let e = if bi == b1 { c1.min(len) } else { len };
                if s < e {
                    out.extend(text.chars().skip(s).take(e - s));
                }
            }
        }
        out
    }

    /// Deletes the exact spanned characters across paragraphs and merges the first and last paragraph seamlessly.
    pub fn delete_and_merge(self, blocks: &mut Vec<DocBlock>) -> (usize, usize) {
        let ((b0, c0), (b1, c1)) = self.ordered();
        if b0 >= blocks.len() || b1 >= blocks.len() {
            return (0, 0);
        }
        if b0 == b1 {
            if let Some(DocBlock::Paragraph { text, runs, .. }) = blocks.get_mut(b0) {
                let len = char_len(text);
                let (a, b) = (c0.min(len), c1.min(len));
                if a < b {
                    let mut pa = decode_runs(runs, len);
                    crate::engine::richtext::replace_range(
                        text,
                        &mut pa,
                        a,
                        b,
                        "",
                        CharStyle::default(),
                    );
                    *runs = encode_runs(&pa);
                }
                return (b0, a);
            }
            return (b0, 0);
        }

        // Extract surviving prefix of b0 and surviving suffix of b1
        let (pref_t, pref_a) = match blocks.get(b0) {
            Some(DocBlock::Paragraph { text, runs, .. }) => {
                let len = char_len(text);
                let cut = c0.min(len);
                let a = decode_runs(runs, len);
                (
                    text.chars().take(cut).collect::<String>(),
                    a[..cut].to_vec(),
                )
            }
            _ => (String::new(), Vec::new()),
        };
        let (suff_t, suff_a) = match blocks.get(b1) {
            Some(DocBlock::Paragraph { text, runs, .. }) => {
                let len = char_len(text);
                let cut = c1.min(len);
                let a = decode_runs(runs, len);
                (
                    text.chars().skip(cut).collect::<String>(),
                    a[cut..].to_vec(),
                )
            }
            _ => (String::new(), Vec::new()),
        };
        let join_pos = char_len(&pref_t);
        if let Some(DocBlock::Paragraph { text, runs, .. }) = blocks.get_mut(b0) {
            let mut merged_a = pref_a;
            merged_a.extend(suff_a);
            *text = format!("{pref_t}{suff_t}");
            *runs = encode_runs(&merged_a);
        }
        blocks.drain((b0 + 1)..=b1);
        (b0, join_pos)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DocBlock {
    Paragraph {
        id: u32,
        text: String,
        #[serde(default)]
        runs: AttrRuns,
        #[serde(default)]
        props: ParaProps,
    },
    Table(DocTable),
    Image {
        id: u32,
        asset_key: String,
        width_pct: f32,
        align: u8,
        #[serde(default)]
        wrap: ImageWrap,
        #[serde(default)]
        side_note: String,
        caption: String,
    },
    Equation {
        id: u32,
        latex: String,
        caption: String,
        numbered: bool,
    },
    Chart(DocChart),
    SmartArt(DocSmartArt),
    WordArt(DocWordArt),
    FormControl(DocFormControl),
    Float(Floating),
    PageBreak {
        id: u32,
    },
    SectionBreak {
        id: u32,
        next_page: bool,
        landscape: Option<bool>,
        columns: Option<u8>,
    },
}

impl DocBlock {
    #[inline]
    pub fn set_id(&mut self, new: u32) {
        match self {
            Self::Paragraph { id, .. }
            | Self::Image { id, .. }
            | Self::Equation { id, .. }
            | Self::PageBreak { id }
            | Self::SectionBreak { id, .. } => *id = new,
            Self::Table(t) => t.id = new,
            Self::Chart(c) => c.id = new,
            Self::SmartArt(s) => s.id = new,
            Self::WordArt(w) => w.id = new,
            Self::FormControl(f) => f.id = new,
            Self::Float(f) => f.id = new,
        }
    }

    pub fn id(&self) -> u32 {
        match self {
            Self::Paragraph { id, .. }
            | Self::Image { id, .. }
            | Self::Equation { id, .. }
            | Self::PageBreak { id }
            | Self::SectionBreak { id, .. } => *id,
            Self::Table(t) => t.id,
            Self::Chart(c) => c.id,
            Self::SmartArt(s) => s.id,
            Self::WordArt(w) => w.id,
            Self::FormControl(f) => f.id,
            Self::Float(f) => f.id,
        }
    }

    #[inline]
    /// Appends this block's flat text, and one style per character, to `out` and `attrs`.
    pub(crate) fn flatten_into(&self, out: &mut String, attrs: &mut Vec<CharStyle>) {
        match self {
            DocBlock::Paragraph { text, runs, .. } => {
                let n = char_len(text);
                out.push_str(text);
                attrs.extend(decode_runs(runs, n));
            }
            DocBlock::Float(f) => {
                if !f.text.trim().is_empty() {
                    out.push_str(&f.text);
                    attrs.extend(std::iter::repeat_n(CharStyle::default(), char_len(&f.text)));
                }
            }
            DocBlock::PageBreak { .. }
            | DocBlock::SectionBreak {
                next_page: true, ..
            } => {
                out.push('\x0C');
                attrs.push(CharStyle::default());
            }
            DocBlock::SectionBreak {
                next_page: false, ..
            } => {}
            DocBlock::Table(t) => {
                if !t.caption.trim().is_empty() {
                    let n = char_len(&t.caption);
                    out.push_str(&t.caption);
                    attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
                }
            }
            DocBlock::Image { caption, .. } => {
                if !caption.trim().is_empty() {
                    let n = char_len(caption);
                    out.push_str(caption);
                    attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
                }
            }
            DocBlock::Equation { latex, .. } => {
                let s = format!("$${latex}$$");
                let n = char_len(&s);
                out.push_str(&s);
                attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
            }
            DocBlock::Chart(ch) => {
                let n = char_len(&ch.title);
                out.push_str(&ch.title);
                attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
            }
            DocBlock::SmartArt(sa) => {
                let s = format!("{}: {}", sa.title, sa.nodes.join(" → "));
                let n = char_len(&s);
                out.push_str(&s);
                attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
            }
            DocBlock::WordArt(wa) => {
                let n = char_len(&wa.text);
                out.push_str(&wa.text);
                attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
            }
            DocBlock::FormControl(fc) => {
                let n = char_len(&fc.label);
                out.push_str(&fc.label);
                attrs.extend(std::iter::repeat_n(CharStyle::default(), n));
            }
        }
    }

    pub fn heading_level(&self) -> u8 {
        match self {
            Self::Paragraph { text, props, .. } => {
                if props.heading_level > 0 {
                    props.heading_level
                } else {
                    let t = text.trim_start();
                    if t.starts_with("# ") {
                        1
                    } else if t.starts_with("## ") {
                        2
                    } else if t.starts_with("### ") {
                        3
                    } else {
                        0
                    }
                }
            }
            _ => 0,
        }
    }
}

// ============================================================================
// 5. LaTeX -> OOXML OMML (<m:oMath>) Clean-Room Converter
// ============================================================================

fn xml_esc_math(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn read_braced(s: &str) -> (&str, &str) {
    let t = s.trim_start();
    if let Some(rest) = t.strip_prefix('{') {
        let mut depth = 1usize;
        for (idx, ch) in rest.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return (&rest[..idx], &rest[idx + 1..]);
                    }
                }
                _ => {}
            }
        }
        (rest, "")
    } else if let Some(ch) = t.chars().next() {
        (&t[..ch.len_utf8()], &t[ch.len_utf8()..])
    } else {
        ("", "")
    }
}

fn omml_run(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("<m:r><m:t>{}</m:t></m:r>", xml_esc_math(s))
    }
}

fn latex_expr_to_omml_inner(expr: &str, depth: u8) -> String {
    if depth > 8 {
        return omml_run(expr);
    }
    let mut out = String::with_capacity(expr.len() * 3);
    let mut rest = expr.trim();
    let mut plain = String::new();
    let flush = |plain: &mut String, out: &mut String| {
        if !plain.is_empty() {
            out.push_str(&omml_run(plain));
            plain.clear();
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(r"\frac") {
            flush(&mut plain, &mut out);
            let (num, r1) = read_braced(after);
            let (den, r2) = read_braced(r1);
            let _ = write!(
                out,
                "<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>",
                latex_expr_to_omml_inner(num, depth + 1),
                latex_expr_to_omml_inner(den, depth + 1)
            );
            rest = r2;
            continue;
        }
        if let Some(after) = rest.strip_prefix(r"\sqrt") {
            flush(&mut plain, &mut out);
            let (arg, r1) = read_braced(after);
            let _ = write!(
                out,
                "<m:rad><m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/><m:e>{}</m:e></m:rad>",
                latex_expr_to_omml_inner(arg, depth + 1)
            );
            rest = r1;
            continue;
        }
        if let Some(after_bs) = rest.strip_prefix('\\') {
            let cmd_len = after_bs
                .bytes()
                .take_while(|b| b.is_ascii_alphabetic())
                .count();
            let cmd = &after_bs[..cmd_len];
            let sym = match cmd {
                "alpha" => "α",
                "beta" => "β",
                "gamma" => "γ",
                "delta" => "δ",
                "Delta" => "Δ",
                "epsilon" => "ε",
                "theta" => "θ",
                "lambda" => "λ",
                "mu" => "μ",
                "pi" => "π",
                "sigma" => "σ",
                "Sigma" => "Σ",
                "omega" => "ω",
                "Omega" => "Ω",
                "phi" => "φ",
                "sum" => "∑",
                "int" => "∫",
                "prod" => "∏",
                "infty" => "∞",
                "pm" => "±",
                "times" => "×",
                "cdot" => "·",
                "neq" => "≠",
                "leq" => "≤",
                "geq" => "≥",
                "approx" => "≈",
                "to" | "rightarrow" => "→",
                "partial" => "∂",
                "nabla" => "∇",
                _ => "",
            };
            if !sym.is_empty() {
                plain.push_str(sym);
                rest = &after_bs[cmd_len..];
                continue;
            } else if cmd_len > 0 {
                rest = &after_bs[cmd_len..];
                continue;
            }
        }
        if rest.starts_with('^') || rest.starts_with('_') {
            let is_sup = rest.starts_with('^');
            let base = plain.pop().map(|c| c.to_string()).unwrap_or_default();
            flush(&mut plain, &mut out);
            let (arg, r1) = read_braced(&rest[1..]);
            let inner = latex_expr_to_omml_inner(arg, depth + 1);
            if is_sup {
                let _ = write!(
                    out,
                    "<m:sSup><m:e>{}</m:e><m:sup>{inner}</m:sup></m:sSup>",
                    omml_run(&base)
                );
            } else {
                let _ = write!(
                    out,
                    "<m:sSub><m:e>{}</m:e><m:sub>{inner}</m:sub></m:sSub>",
                    omml_run(&base)
                );
            }
            rest = r1;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if !matches!(ch, '{' | '}') {
            plain.push(ch);
        }
        rest = &rest[ch.len_utf8()..];
    }
    flush(&mut plain, &mut out);
    out
}

/// Converts a LaTeX math string into native OOXML `<m:oMathPara><m:oMath>…</m:oMath></m:oMathPara>`.
pub fn latex_to_omml(latex: &str) -> String {
    format!(
        "<m:oMathPara><m:oMath>{}</m:oMath></m:oMathPara>",
        latex_expr_to_omml_inner(latex, 0)
    )
}

// ============================================================================
// 6. Automatic Overflow Pagination Solver + Page-Bottom Footnotes
// ============================================================================

/// One block (or split sub-slice of a tall Table / long Paragraph) placed on a physical page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageBlockSlice {
    pub block_idx: usize,
    /// For split tables: `(start_row, end_row_exclusive)` on this page. `start_row > 0` repeats header row 0!
    pub row_range: Option<(usize, usize)>,
    /// For split long paragraphs: `(start_visual_line, end_visual_line_exclusive)` on this page.
    pub line_range: Option<(usize, usize)>,
}

impl PageBlockSlice {
    #[inline]
    pub const fn whole(block_idx: usize) -> Self {
        Self {
            block_idx,
            row_range: None,
            line_range: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageSlice {
    pub block_indices: Vec<usize>,
    /// True vertical column-fill buckets with mid-block split slices!
    pub column_slices: Vec<Vec<PageBlockSlice>>,
    pub landscape: bool,
    pub columns: u8,
    pub footnotes: Vec<(String, String)>,
}

pub fn collect_footnote_defs(blocks: &[DocBlock]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for blk in blocks {
        if let DocBlock::Paragraph { text, .. } = blk
            && let Some(rest) = text.trim_start().strip_prefix("[^")
            && let Some((id, body)) = rest.split_once("]:")
        {
            let clean_id = id.trim();
            if !clean_id.is_empty() {
                map.insert(clean_id.to_owned(), body.trim().to_owned());
            }
        }
    }
    map
}

fn paragraph_line_metrics(
    blk: &DocBlock,
    col_w_px: f32,
    meta: &FlowMeta,
    setup: &PageSetup,
    zoom: f32,
) -> (usize, f32, f32) {
    let base_pt = f32::from(meta.default_size_pt.clamp(8, 28));
    if let DocBlock::Paragraph { text, props, .. } = blk {
        let hl = blk.heading_level();
        let sz_px = match hl {
            1 => (base_pt + 7.0) * 1.333 * zoom,
            2 => (base_pt + 4.0) * 1.333 * zoom,
            3 => (base_pt + 2.0) * 1.333 * zoom,
            4 => (base_pt + 12.0) * 1.333 * zoom,
            _ => base_pt * 1.333 * zoom,
        };
        let line_h = sz_px
            * 1.28
            * props
                .line_spacing
                .unwrap_or(meta.line_spacing)
                .clamp(1.0, 2.4);
        let ind = (props.indent_left_mm + props.indent_right_mm) * 3.78 * zoom;
        let eff_w = (col_w_px - ind).max(80.0);
        let cpl = ((eff_w / (sz_px * 0.54)).floor() as usize).max(12);
        let lines = text
            .split('\n')
            .map(|l| (l.chars().count().max(1)).div_ceil(cpl))
            .sum::<usize>()
            .max(1);
        let extra = props.space_before_pt * zoom
            + props.space_after_pt.unwrap_or(setup.para_after_pt) * 0.65 * zoom
            + 6.0;
        (lines, line_h, extra)
    } else {
        (1, 20.0, 0.0)
    }
}

fn estimate_block_height_px(
    blk: &DocBlock,
    body_w_px: f32,
    meta: &FlowMeta,
    setup: &PageSetup,
    zoom: f32,
) -> f32 {
    match blk {
        DocBlock::Paragraph { .. } => {
            let (lines, lh, extra) = paragraph_line_metrics(blk, body_w_px, meta, setup, zoom);
            lines as f32 * lh + extra
        }
        DocBlock::Float(_) => 0.0,
        DocBlock::Table(t) => 46.0 + (t.rows.len().max(1) as f32) * 30.0,
        DocBlock::Image { width_pct, .. } => {
            (body_w_px * width_pct.clamp(0.2, 1.0) * 0.56).clamp(110.0, 380.0) + 48.0
        }
        DocBlock::Equation { .. } => 84.0,
        DocBlock::Chart(_) => 210.0,
        DocBlock::SmartArt(_) => 152.0,
        DocBlock::WordArt(w) => (f32::from(w.size_pt) * 1.6 * zoom).clamp(48.0, 120.0) + 28.0,
        DocBlock::FormControl(_) => 44.0,
        DocBlock::PageBreak { .. } | DocBlock::SectionBreak { .. } => 0.0,
    }
}

/// Automatically paginates `blocks` into physical pages honoring:
/// - **Mid-Table Page Splitting** (splits tall tables across pages & repeats header row 0 automatically!)
/// - **Mid-Paragraph Page Splitting** with **Widow/Orphan Control** (`>= 2` lines kept on both pages!)
/// - True vertical column fill (`column_slices`), `SectionBreak`, `PageBreak`, `keep_with_next`, & bottom footnotes!
pub fn paginate_blocks(
    blocks: &[DocBlock],
    body_h_px: f32,
    body_w_px: f32,
    meta: &FlowMeta,
    setup: &PageSetup,
    zoom: f32,
) -> Vec<PageSlice> {
    let mut cur_land = setup.landscape;
    let mut cur_cols = setup.columns().clamp(1, 3);
    let make_page = |land: bool, cols: u8| PageSlice {
        block_indices: Vec::new(),
        column_slices: vec![Vec::new(); cols as usize],
        landscape: land,
        columns: cols,
        footnotes: Vec::new(),
    };
    if blocks.is_empty() {
        return vec![make_page(cur_land, cur_cols)];
    }

    let fn_defs = collect_footnote_defs(blocks);
    let max_h = body_h_px.max(200.0);
    let mut pages: Vec<PageSlice> = vec![make_page(cur_land, cur_cols)];
    let mut cur_col = 0usize;
    let mut used_h = 0.0_f32;

    let advance_col_or_page = |pages: &mut Vec<PageSlice>,
                               cur_col: &mut usize,
                               used_h: &mut f32,
                               cur_land: bool,
                               cur_cols: u8| {
        if *cur_col + 1 < cur_cols as usize {
            *cur_col += 1;
            *used_h = 0.0;
        } else {
            pages.push(make_page(cur_land, cur_cols));
            *cur_col = 0;
            *used_h = 0.0;
        }
    };

    for (bi, blk) in blocks.iter().enumerate() {
        if matches!(blk, DocBlock::PageBreak { .. }) {
            let Some(pg) = pages.last_mut() else { continue };
            pg.block_indices.push(bi);
            let col_idx = cur_col.min(pg.column_slices.len().saturating_sub(1));
            pg.column_slices[col_idx].push(PageBlockSlice::whole(bi));
            pages.push(make_page(cur_land, cur_cols));
            cur_col = 0;
            used_h = 0.0;
            continue;
        }
        if let DocBlock::SectionBreak {
            next_page,
            landscape,
            columns,
            ..
        } = *blk
        {
            let Some(pg) = pages.last_mut() else { continue };
            pg.block_indices.push(bi);
            let col_idx = cur_col.min(pg.column_slices.len().saturating_sub(1));
            pg.column_slices[col_idx].push(PageBlockSlice::whole(bi));
            if let Some(l) = landscape {
                cur_land = l;
            }
            if let Some(c) = columns {
                cur_cols = c.clamp(1, 3);
            }
            if next_page {
                pages.push(make_page(cur_land, cur_cols));
                cur_col = 0;
                used_h = 0.0;
            }
            continue;
        }

        let col_w = (body_w_px / (cur_cols as f32)).max(100.0);

        // 1. Mid-Table Page Splitting with automatic Repeating Header Row!
        if let DocBlock::Table(tbl) = blk {
            let row_h = 30.0_f32;
            let header_chrome = 50.0_f32;
            let total_rows = tbl.rows.len();
            let full_h = header_chrome + (total_rows as f32) * row_h;
            // What does not fit on the rest of the page goes on over it, as in Word.
            if used_h + full_h > max_h && total_rows > 3 {
                let mut r_cursor = 0usize;
                while r_cursor < total_rows {
                    let rem_h = max_h - used_h;
                    let repeat_hdr_h = if r_cursor > 0 && tbl.header_row {
                        row_h
                    } else {
                        0.0
                    };
                    let fit_rows = (((rem_h - header_chrome - repeat_hdr_h) / row_h).floor()
                        as isize)
                        .max(0) as usize;
                    if fit_rows < 2 && used_h > 0.0 {
                        advance_col_or_page(
                            &mut pages,
                            &mut cur_col,
                            &mut used_h,
                            cur_land,
                            cur_cols,
                        );
                        continue;
                    }
                    let mut take = fit_rows.max(2).min(total_rows - r_cursor);
                    // Never one row alone on the next page.
                    if total_rows - r_cursor - take == 1 && take > 2 {
                        take -= 1;
                    }
                    let r_end = r_cursor + take;
                    let Some(pg) = pages.last_mut() else { break };
                    if !pg.block_indices.contains(&bi) {
                        pg.block_indices.push(bi);
                    }
                    let ci = cur_col.min(pg.column_slices.len() - 1);
                    pg.column_slices[ci].push(PageBlockSlice {
                        block_idx: bi,
                        row_range: Some((r_cursor, r_end)),
                        line_range: None,
                    });
                    used_h += header_chrome + repeat_hdr_h + (take as f32) * row_h;
                    r_cursor = r_end;
                    if r_cursor < total_rows {
                        advance_col_or_page(
                            &mut pages,
                            &mut cur_col,
                            &mut used_h,
                            cur_land,
                            cur_cols,
                        );
                    }
                }
                continue;
            }
        }

        // 2. Mid-Paragraph Page Splitting with Widow/Orphan Control (>= 2 lines on each side)!
        if let DocBlock::Paragraph { props, .. } = blk {
            let (total_lines, lh, extra) = paragraph_line_metrics(blk, col_w, meta, setup, zoom);
            let full_h = total_lines as f32 * lh + extra;
            if props.page_break_before && pages.last().is_some_and(|p| !p.block_indices.is_empty())
            {
                pages.push(make_page(cur_land, cur_cols));
                cur_col = 0;
                used_h = 0.0;
            }
            if total_lines >= 6 && used_h + full_h > max_h {
                let min_wo: usize = if setup.widow_orphan { 2 } else { 1 };
                let mut l_cursor = 0usize;
                while l_cursor < total_lines {
                    let rem_h = max_h - used_h;
                    let fit_lines = ((rem_h / lh).floor() as isize).max(0) as usize;
                    let remaining = total_lines - l_cursor;
                    if fit_lines < min_wo && used_h > 0.0 {
                        advance_col_or_page(
                            &mut pages,
                            &mut cur_col,
                            &mut used_h,
                            cur_land,
                            cur_cols,
                        );
                        continue;
                    }
                    let mut take = fit_lines.max(min_wo).min(remaining);
                    // Avoid stranding a single widow line on the next page
                    if remaining > take && remaining - take < min_wo && take > min_wo {
                        take = remaining - min_wo;
                    }
                    let l_end = l_cursor + take;
                    let Some(pg) = pages.last_mut() else { break };
                    if !pg.block_indices.contains(&bi) {
                        pg.block_indices.push(bi);
                    }
                    let ci = cur_col.min(pg.column_slices.len() - 1);
                    let lr = if l_cursor == 0 && l_end == total_lines {
                        None
                    } else {
                        Some((l_cursor, l_end))
                    };
                    pg.column_slices[ci].push(PageBlockSlice {
                        block_idx: bi,
                        row_range: None,
                        line_range: lr,
                    });
                    used_h += take as f32 * lh + if l_end == total_lines { extra } else { 8.0 };
                    l_cursor = l_end;
                    if l_cursor < total_lines {
                        advance_col_or_page(
                            &mut pages,
                            &mut cur_col,
                            &mut used_h,
                            cur_land,
                            cur_cols,
                        );
                    }
                }
                continue;
            }
        }

        // 3. Standard atomic block placement with keep_with_next & widow_orphan padding
        let h = estimate_block_height_px(blk, col_w, meta, setup, zoom);
        let widow_pad = if setup.widow_orphan { 24.0 } else { 0.0 };
        let kwn_extra = if (matches!(blk, DocBlock::Paragraph { props, .. } if props.keep_with_next)
            || blk.heading_level() > 0)
            && let Some(next_b) = blocks.get(bi + 1)
        {
            estimate_block_height_px(next_b, col_w, meta, setup, zoom).min(110.0)
        } else {
            0.0
        };

        if used_h > 0.0 && used_h + h + kwn_extra + widow_pad > max_h {
            advance_col_or_page(&mut pages, &mut cur_col, &mut used_h, cur_land, cur_cols);
        }

        let Some(pg) = pages.last_mut() else { continue };
        pg.block_indices.push(bi);
        let bucket_idx = cur_col.min(pg.column_slices.len().saturating_sub(1));
        pg.column_slices[bucket_idx].push(PageBlockSlice::whole(bi));
        used_h += h;

        if !fn_defs.is_empty()
            && let DocBlock::Paragraph { text, .. } = blk
            && !text.trim_start().starts_with("[^")
        {
            let mut rest = text.as_str();
            while let Some(pos) = rest.find("[^") {
                let after = &rest[pos + 2..];
                if let Some(end) = after.find(']') {
                    let fid = after[..end].trim();
                    if let Some(body) = fn_defs.get(fid)
                        && !pg.footnotes.iter().any(|(id, _)| id == fid)
                    {
                        pg.footnotes.push((fid.to_owned(), body.clone()));
                    }
                    rest = &after[end + 1..];
                } else {
                    break;
                }
            }
        }
    }
    pages
}

// ============================================================================
// 7. Citations & Bibliography (APA 7, MLA 9, Chicago, IEEE, Harvard)
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CitationStyle {
    #[default]
    Apa7,
    Mla9,
    Chicago,
    Ieee,
    Harvard,
}

impl CitationStyle {
    pub const ALL: [Self; 5] = [
        Self::Apa7,
        Self::Mla9,
        Self::Chicago,
        Self::Ieee,
        Self::Harvard,
    ];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Apa7 => "APA 7th",
            Self::Mla9 => "MLA 9th",
            Self::Chicago => "Chicago",
            Self::Ieee => "IEEE",
            Self::Harvard => "Harvard",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CitationSource {
    pub id: u32,
    pub author: String,
    pub title: String,
    pub year: String,
    pub publisher: String,
    pub url: String,
}

impl Default for CitationSource {
    fn default() -> Self {
        Self {
            id: 1,
            author: String::new(),
            title: String::new(),
            year: String::new(),
            publisher: String::new(),
            url: String::new(),
        }
    }
}

impl CitationSource {
    #[inline]
    pub fn surname(&self) -> &str {
        let a = self.author.trim();
        if let Some((last, _)) = a.split_once(',') {
            last.trim()
        } else {
            a.split_whitespace().last().unwrap_or("Anon")
        }
    }

    pub fn format_inline(&self, style: CitationStyle, index_1based: usize) -> String {
        let last = self.surname();
        let yr = if self.year.trim().is_empty() {
            "n.d."
        } else {
            self.year.trim()
        };
        match style {
            CitationStyle::Apa7 | CitationStyle::Harvard => format!("({last}, {yr})"),
            CitationStyle::Mla9 => format!("({last})"),
            CitationStyle::Chicago => format!("({last} {yr})"),
            CitationStyle::Ieee => format!("[{index_1based}]"),
        }
    }

    pub fn format_bib_entry(&self, style: CitationStyle, index_1based: usize) -> String {
        let author = if self.author.trim().is_empty() {
            "Anonymous"
        } else {
            self.author.trim()
        };
        let yr = if self.year.trim().is_empty() {
            "n.d."
        } else {
            self.year.trim()
        };
        let title = self.title.trim();
        let pub_part = if self.publisher.trim().is_empty() {
            String::new()
        } else {
            format!(" {}.", self.publisher.trim())
        };
        let url_part = if self.url.trim().is_empty() {
            String::new()
        } else {
            format!(" {}", self.url.trim())
        };
        match style {
            CitationStyle::Apa7 => format!("{author} ({yr}). {title}.{pub_part}{url_part}"),
            CitationStyle::Mla9 => format!("{author}. \"{title}.\"{pub_part} {yr}.{url_part}"),
            CitationStyle::Chicago => format!("{author}. {yr}. {title}.{pub_part}{url_part}"),
            CitationStyle::Ieee => {
                format!("[{index_1based}] {author}, \"{title},\"{pub_part} {yr}.{url_part}")
            }
            CitationStyle::Harvard => format!("{author} ({yr}) {title}.{pub_part}{url_part}"),
        }
    }
}

pub fn format_bibliography(sources: &[CitationSource], style: CitationStyle) -> String {
    if sources.is_empty() {
        return String::new();
    }
    let mut ordered: Vec<&CitationSource> = sources.iter().collect();
    if style != CitationStyle::Ieee {
        ordered.sort_by(|a, b| {
            cmp_ascii_icase(a.surname(), b.surname()).then_with(|| a.year.cmp(&b.year))
        });
    }
    let mut out = String::with_capacity(ordered.len() * 96 + 16);
    out.push_str("\nReferences\n");
    for (pos, src) in ordered.into_iter().enumerate() {
        out.push_str(&src.format_bib_entry(style, pos + 1));
        out.push('\n');
    }
    out
}

#[inline]
fn cmp_ascii_icase(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes()
        .map(|x| x.to_ascii_lowercase())
        .cmp(b.bytes().map(|x| x.to_ascii_lowercase()))
}

// ============================================================================
// 8. Comments, Track Changes (Inline Word Diff + Per-Hunk Accept/Reject)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocComment {
    pub id: u32,
    pub author: String,
    pub anchor_excerpt: String,
    pub body: String,
    pub timestamp: String,
    pub resolved: bool,
    /// Where `anchor_excerpt` starts in the flat text.
    pub char_offset: usize,
    pub block_id: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<CommentReply>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommentReply {
    pub author: String,
    pub body: String,
    pub timestamp: String,
}

impl Default for DocComment {
    fn default() -> Self {
        Self {
            id: 1,
            author: "Author".to_owned(),
            anchor_excerpt: String::new(),
            body: String::new(),
            timestamp: String::new(),
            resolved: false,
            char_offset: 0,
            block_id: 0,
            replies: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevisionKind {
    Insert,
    Delete,
    Replace,
}

impl RevisionKind {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Insert => "Inserted",
            Self::Delete => "Deleted",
            Self::Replace => "Changed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkupMode {
    #[default]
    AllMarkup,
    SimpleMarkup,
    NoMarkup,
    Original,
}

impl MarkupMode {
    pub const ALL: [Self; 4] = [
        Self::AllMarkup,
        Self::SimpleMarkup,
        Self::NoMarkup,
        Self::Original,
    ];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AllMarkup => "All Markup",
            Self::SimpleMarkup => "Simple",
            Self::NoMarkup => "No Markup",
            Self::Original => "Original",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedRevision {
    pub id: u32,
    /// The line in the old text. For an insertion, the old line it goes before.
    pub old_line: usize,
    /// The line in the new text. For a deletion, the new line it stood before.
    pub new_line: usize,
    pub author: String,
    pub kind: RevisionKind,
    pub before: String,
    pub after: String,
    pub timestamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineDiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

/// What changed inside a line, word by word.
pub fn inline_word_diff<'a>(old: &'a str, new: &'a str) -> Vec<InlineDiffOp<'a>> {
    use crate::engine::text_diff::{Op, diff};
    let (a, b) = (words(old), words(new));
    let ops = diff(&a, &b);
    let mut out = Vec::with_capacity(ops.len());
    let (mut i, mut j) = (0, 0);
    let (mut gone, mut come) = (Vec::new(), Vec::new());
    for (k, op) in ops.iter().enumerate() {
        match op {
            Op::Delete => {
                gone.push(InlineDiffOp::Delete(a[i]));
                i += 1;
            }
            Op::Insert => {
                come.push(InlineDiffOp::Insert(b[j]));
                j += 1;
            }
            // A space between two changes belongs to them, so whole phrases read as one change.
            Op::Equal
                if a[i].trim().is_empty()
                    && !(gone.is_empty() && come.is_empty())
                    && ops.get(k + 1).is_some_and(|next| *next != Op::Equal) =>
            {
                gone.push(InlineDiffOp::Delete(a[i]));
                come.push(InlineDiffOp::Insert(b[j]));
                (i, j) = (i + 1, j + 1);
            }
            Op::Equal => {
                out.append(&mut gone);
                out.append(&mut come);
                out.push(InlineDiffOp::Equal(a[i]));
                (i, j) = (i + 1, j + 1);
            }
        }
    }
    out.append(&mut gone);
    out.append(&mut come);
    out
}

/// Words, runs of spaces, and every other character on its own; so are Chinese and Japanese ones,
/// which have no spaces between words.
fn words(text: &str) -> Vec<&str> {
    let kind = |c: char| match c {
        c if c.is_whitespace() => 1,
        '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}' => 0,
        // Marks stay with their letter.
        c if c.is_alphanumeric() || matches!(c, '_' | '\'' | '\u{300}'..='\u{36F}') => 2,
        '\u{900}'..='\u{DFF}' => 2,
        _ => 0,
    };
    let mut out = Vec::new();
    let (mut start, mut last) = (0, 0);
    for (at, c) in text.char_indices() {
        let now = kind(c);
        if at > 0 && (now == 0 || now != last) {
            out.push(&text[start..at]);
            start = at;
        }
        last = now;
    }
    if !text.is_empty() {
        out.push(&text[start..]);
    }
    out
}

impl MailMergeTable {
    pub fn sample() -> Self {
        Self::from_csv(
            "FirstName,LastName,Email,Company\nAlex,Rivera,alex@example.com,Helvetia Lab\nLina,Keller,lina@example.com,Zurich Studio\nMarco,Weber,marco@example.com,Alpine Audio",
        )
    }

    pub fn from_csv(csv: &str) -> Self {
        let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
        let Some(hdr_line) = lines.next() else {
            return Self::default();
        };
        let headers = parse_csv_row(hdr_line);
        let mut rows = Vec::new();
        for line in lines {
            let mut row = parse_csv_row(line);
            row.resize(headers.len(), String::new());
            rows.push(row);
        }
        Self { headers, rows }
    }

    /// Evaluates Word Mail Merge `{{IF Field == "Value" THEN "TrueText" ELSE "FalseText"}}` rules
    /// plus `«Field»` and `{{Field}}` placeholders for record `record_idx`.
    pub fn render_record(&self, template: &str, record_idx: usize) -> String {
        let Some(row) = self.rows.get(record_idx) else {
            return template.to_owned();
        };
        let mut out = eval_merge_if_rules(template, &self.headers, row);
        let mut tok = String::with_capacity(32);
        for (i, hdr) in self.headers.iter().enumerate() {
            let val = row.get(i).map(String::as_str).unwrap_or("");
            tok.clear();
            tok.push('\u{00AB}');
            tok.push_str(hdr);
            tok.push('\u{00BB}');
            if out.contains(tok.as_str()) {
                out = out.replace(tok.as_str(), val);
            }
            tok.clear();
            tok.push_str("{{");
            tok.push_str(hdr);
            tok.push_str("}}");
            if out.contains(tok.as_str()) {
                out = out.replace(tok.as_str(), val);
            }
        }
        out
    }

    pub fn filtered_indices(
        &self,
        filter_col: Option<usize>,
        filter_query: &str,
        sort_col: Option<usize>,
        ascending: bool,
    ) -> Vec<usize> {
        let q_bytes = filter_query.trim().as_bytes();
        let contains_icase = |hay: &str| -> bool {
            let hb = hay.as_bytes();
            if q_bytes.len() > hb.len() {
                return false;
            }
            hb.windows(q_bytes.len())
                .any(|w| w.eq_ignore_ascii_case(q_bytes))
        };
        let mut idxs: Vec<usize> = (0..self.rows.len())
            .filter(|&ri| {
                if q_bytes.is_empty() {
                    return true;
                }
                let row = &self.rows[ri];
                match filter_col {
                    Some(ci) => row.get(ci).is_some_and(|v| contains_icase(v)),
                    None => row.iter().any(|v| contains_icase(v)),
                }
            })
            .collect();
        if let Some(sc) = sort_col {
            idxs.sort_unstable_by(|&a, &b| {
                let va = self.rows[a].get(sc).map(String::as_str).unwrap_or("");
                let vb = self.rows[b].get(sc).map(String::as_str).unwrap_or("");
                let ord = cmp_ascii_icase(va, vb);
                if ascending { ord } else { ord.reverse() }
            });
        }
        idxs
    }
}

fn eval_merge_if_rules(template: &str, headers: &[String], row: &[String]) -> String {
    if !template.contains("{{IF ") {
        return template.to_owned();
    }
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(pos) = rest.find("{{IF ") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 5..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let expr = &after[..end];
        if let Some((cond_part, branches)) = expr.split_once(" THEN ") {
            let (t_branch, f_branch) = branches.split_once(" ELSE ").unwrap_or((branches, ""));
            let (lhs, op_ne, rhs) = if let Some((l, r)) = cond_part.split_once("!=") {
                (l.trim(), true, r.trim().trim_matches('"'))
            } else if let Some((l, r)) = cond_part.split_once("==") {
                (l.trim(), false, r.trim().trim_matches('"'))
            } else if let Some((l, r)) = cond_part.split_once('=') {
                (l.trim(), false, r.trim().trim_matches('"'))
            } else {
                (cond_part.trim(), false, "")
            };
            let val = headers
                .iter()
                .position(|h| h.eq_ignore_ascii_case(lhs))
                .and_then(|i| row.get(i))
                .map(String::as_str)
                .unwrap_or("");
            let matched = if rhs.is_empty() {
                !val.trim().is_empty()
            } else {
                val.trim().eq_ignore_ascii_case(rhs)
            };
            let cond_ok = if op_ne { !matched } else { matched };
            let chosen = if cond_ok { t_branch } else { f_branch }
                .trim()
                .trim_matches('"');
            out.push_str(chosen);
        } else {
            out.push_str(&rest[pos..pos + 5 + end + 2]);
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

fn parse_csv_row(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' | ';' if !in_quotes => {
                cells.push(cur.trim().to_owned());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    cells.push(cur.trim().to_owned());
    cells
}

// ============================================================================
// 11. Pictures for the PDF export
// ============================================================================

fn decode_rgb_for_pdf(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in img.pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        rgb.push((px[0] as f32 * a + 255.0 * inv).round() as u8);
        rgb.push((px[1] as f32 * a + 255.0 * inv).round() as u8);
        rgb.push((px[2] as f32 * a + 255.0 * inv).round() as u8);
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&rgb).ok()?;
    let compressed = enc.finish().ok()?;
    Some((w, h, compressed))
}

/// Computes the next list prefix when pressing Enter or clicking Numbered List on block `prev_text`.
pub fn next_list_marker(prev_text: &str, indent_mm: f32, scheme: ListScheme) -> Option<String> {
    let t = prev_text.trim_start();
    if t.starts_with("• ") || t.starts_with("◦ ") || t.starts_with("▪ ") {
        let depth = (indent_mm / 10.0).round() as usize;
        return Some(
            match depth % 3 {
                0 => "• ",
                1 => "◦ ",
                _ => "▪ ",
            }
            .to_owned(),
        );
    }
    if t.starts_with("[ ] ") || t.starts_with("[x] ") {
        return Some("[ ] ".to_owned());
    }
    // Match `1. `, `1.1. `, `a. `, `i. `
    if let Some((head, _)) = t.split_once(". ") {
        if head.chars().all(|c| c.is_ascii_digit() || c == '.') && !head.is_empty() {
            if let Some((prefix, last)) = head.rsplit_once('.')
                && let Ok(n) = last.parse::<usize>()
            {
                return Some(format!("{prefix}.{}. ", n + 1));
            }
            if let Ok(n) = head.parse::<usize>() {
                let depth = (indent_mm / 10.0).round() as usize;
                if scheme == ListScheme::Hierarchical && depth > 0 {
                    return Some(format!("{n}.1. "));
                }
                return Some(format!("{}. ", n + 1));
            }
        }
        if head.len() == 1 && head.as_bytes()[0].is_ascii_lowercase() {
            let next_c = ((head.as_bytes()[0] - b'a' + 1) % 26 + b'a') as char;
            return Some(format!("{next_c}. "));
        }
        if head
            .chars()
            .all(|c| matches!(c, 'i' | 'v' | 'x' | 'l' | 'c'))
            && !head.is_empty()
        {
            // Count roman value simply for i..xxx
            let mut val = 0usize;
            for ch in head.chars() {
                val += match ch {
                    'i' => 1,
                    'v' => 5,
                    'x' => 10,
                    'l' => 50,
                    _ => 100,
                };
            }
            return Some(format!("{}. ", to_lower_roman(val + 1)));
        }
    }
    None
}

pub fn format_list_marker(index_1based: usize, indent_mm: f32, scheme: ListScheme) -> String {
    let depth = (indent_mm / 10.0).round() as usize;
    match scheme {
        ListScheme::Decimal => format!("{index_1based}. "),
        ListScheme::Hierarchical => {
            if depth == 0 {
                format!("{index_1based}. ")
            } else if depth == 1 {
                format!("1.{index_1based}. ")
            } else {
                format!("1.1.{index_1based}. ")
            }
        }
        ListScheme::LowerAlpha => format!(
            "{}. ",
            (((index_1based.saturating_sub(1)) % 26) as u8 + b'a') as char
        ),
        ListScheme::LowerRoman => format!("{}. ", to_lower_roman(index_1based.max(1))),
    }
}

/// Collects live Cross-Reference targets (Headings, Bookmarks, Tables, Figures, Equations) across `blocks`.
pub fn collect_cross_ref_targets(blocks: &[DocBlock]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut tables = 0u32;
    let mut eq_n = 0usize;
    for blk in blocks {
        match blk {
            DocBlock::Paragraph { text, .. } => {
                let hl = blk.heading_level();
                if hl > 0 {
                    let clean = text.trim_start_matches('#').trim();
                    if !clean.is_empty() {
                        out.push((
                            format!("Heading {hl}: {clean}"),
                            format!("(see Section \u{201C}{clean}\u{201D})"),
                        ));
                    }
                }
                for (bm, _) in extract_bookmarks(text) {
                    out.push((format!("Bookmark #{bm}"), format!("(see #{bm})")));
                }
            }
            DocBlock::Table(t) => {
                tables += 1;
                let name = match t.caption.trim() {
                    "" => format!("Table {tables}"),
                    named => named.to_owned(),
                };
                out.push((format!("Table: {name}"), format!("(see {name})")));
            }
            DocBlock::Image { caption, .. } if !caption.trim().is_empty() => {
                out.push((format!("Figure: {caption}"), format!("(see {caption})")));
            }
            DocBlock::Equation {
                caption, numbered, ..
            } => {
                if *numbered {
                    eq_n += 1;
                }
                let lbl = if caption.trim().is_empty() {
                    format!("Equation ({eq_n})")
                } else {
                    caption.clone()
                };
                out.push((lbl.clone(), format!("(see {lbl})")));
            }
            _ => {}
        }
    }
    out
}

/// Map each block index in `blocks` to its 1-based physical page number using the standard page geometry.
pub fn block_page_numbers(blocks: &[DocBlock], meta: &FlowMeta, setup: &PageSetup) -> Vec<usize> {
    let (pw, ph) = setup.paper_mm();
    let m = setup.safe_margins_mm();
    let body_w = ((pw - m[1] - m[3]) * 3.78).max(160.0);
    let body_h = ((ph - m[0] - m[2]) * 3.78).max(200.0);
    let pages = paginate_blocks(blocks, body_h, body_w, meta, setup, 1.0);
    let mut out = vec![1usize; blocks.len()];
    for (pi, pg) in pages.iter().enumerate() {
        for &bi in &pg.block_indices {
            if let Some(slot) = out.get_mut(bi)
                && *slot == 1
                && pi > 0
            {
                *slot = pi + 1;
            }
        }
    }
    out
}

/// Format a Table of Contents block with indentation, dot leaders, and real formatted page numbers.
pub fn build_toc_with_pages(blocks: &[DocBlock], meta: &FlowMeta, setup: &PageSetup) -> String {
    let pages = block_page_numbers(blocks, meta, setup);
    let mut lines = Vec::new();
    for (bi, blk) in blocks.iter().enumerate() {
        let DocBlock::Paragraph { text, runs, .. } = blk else {
            continue;
        };
        if WordDocumentData::is_listing(text) {
            continue;
        }
        let hl = blk.heading_level();
        let hl = if hl > 0 {
            hl
        } else {
            match runs
                .first()
                .map(|(_, st)| crate::engine::styles::ParaStyle::classify(st))
            {
                Some(crate::engine::styles::ParaStyle::Heading(n @ 1..=6)) => n,
                _ => 0,
            }
        };
        if hl == 0 {
            continue;
        }
        let clean = text
            .lines()
            .next()
            .unwrap_or("")
            .trim_start_matches('#')
            .trim();
        if clean.is_empty() {
            continue;
        }
        let indent = "  ".repeat(hl.saturating_sub(1) as usize);
        let pg_num = setup.format_page_num(pages.get(bi).copied().unwrap_or(1));
        lines.push(format!("{indent}{clean} \u{2026}\u{2026}\u{2026} {pg_num}"));
    }
    if lines.is_empty() {
        return String::new();
    }
    format!("Table of Contents\n{}", lines.join("\n"))
}

fn renumber_caption_str(s: &str, kind: &str, num: u32) -> Option<String> {
    let trimmed = s.trim_start();
    let lead_len = s.len() - trimmed.len();
    let after_kind = trimmed.strip_prefix(kind)?;
    let ws_and_rest = after_kind.trim_start();
    let digits = ws_and_rest
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits == 0 {
        return None;
    }
    let sep_len = after_kind.len() - ws_and_rest.len();
    let tail = &ws_and_rest[digits..];
    Some(format!(
        "{}{kind}{}{num}{tail}",
        &s[..lead_len],
        &after_kind[..sep_len]
    ))
}

/// Sequentially renumber `Figure N`, `Table N`, and `Equation N` captions across `blocks`.
/// Returns how many captions were changed.
pub fn renumber_captions(blocks: &mut [DocBlock]) -> usize {
    let mut fig = 0u32;
    let mut tbl = 0u32;
    let mut eq = 0u32;
    let mut changed = 0usize;
    let apply = |s: &mut String, kind: &str, counter: &mut u32, changed: &mut usize| -> bool {
        let probe = renumber_caption_str(s, kind, *counter + 1);
        if let Some(next) = probe {
            *counter += 1;
            if *s != next {
                *s = next;
                *changed += 1;
            }
            true
        } else {
            false
        }
    };
    for blk in blocks.iter_mut() {
        match blk {
            DocBlock::Paragraph { text, .. } => {
                if !apply(text, "Figure", &mut fig, &mut changed)
                    && !apply(text, "Table", &mut tbl, &mut changed)
                {
                    let _ = apply(text, "Equation", &mut eq, &mut changed);
                }
            }
            DocBlock::Image { caption, .. } => {
                let _ = apply(caption, "Figure", &mut fig, &mut changed);
            }
            DocBlock::Table(t) => {
                let _ = apply(&mut t.caption, "Table", &mut tbl, &mut changed);
            }
            DocBlock::Equation { caption, .. } => {
                let _ = apply(caption, "Equation", &mut eq, &mut changed);
            }
            _ => {}
        }
    }
    changed
}

/// Build a Table of Figures listing with real formatted page numbers and dot leaders.
pub fn build_table_of_figures_with_pages(
    blocks: &[DocBlock],
    meta: &FlowMeta,
    setup: &PageSetup,
) -> String {
    let pages = block_page_numbers(blocks, meta, setup);
    let mut lines = Vec::new();
    for (bi, blk) in blocks.iter().enumerate() {
        let label = match blk {
            DocBlock::Paragraph { text, .. } => {
                let t = text.lines().next().unwrap_or("").trim();
                if t.starts_with("Figure ") || t.starts_with("Table ") || t.starts_with("Equation ")
                {
                    Some(t)
                } else {
                    None
                }
            }
            DocBlock::Image { caption, .. } if !caption.trim().is_empty() => Some(caption.trim()),
            DocBlock::Table(t) if !t.caption.trim().is_empty() => Some(t.caption.trim()),
            DocBlock::Equation { caption, .. } if !caption.trim().is_empty() => {
                Some(caption.trim())
            }
            _ => None,
        };
        if let Some(lbl) = label {
            let pg = setup.format_page_num(pages.get(bi).copied().unwrap_or(1));
            lines.push(format!("{lbl} \u{2026}\u{2026}\u{2026} {pg}"));
        }
    }
    if lines.is_empty() {
        return "Table of Figures\n(No captions found \u{2014} use References \u{203A} Insert Caption)"
            .to_owned();
    }
    format!("Table of Figures\n{}", lines.join("\n"))
}

/// Collect Cross-Reference targets with live formatted page numbers.
#[cfg_attr(not(test), allow(dead_code))]
pub fn collect_cross_ref_targets_with_pages(
    blocks: &[DocBlock],
    meta: &FlowMeta,
    setup: &PageSetup,
) -> Vec<(String, String)> {
    let pages = block_page_numbers(blocks, meta, setup);
    let mut out = Vec::new();
    let mut tables = 0u32;
    let mut eq_n = 0usize;
    for (bi, blk) in blocks.iter().enumerate() {
        let pg = setup.format_page_num(pages.get(bi).copied().unwrap_or(1));
        match blk {
            DocBlock::Paragraph { text, .. } => {
                let hl = blk.heading_level();
                if hl > 0 && !WordDocumentData::is_listing(text) {
                    let clean = text.trim_start_matches('#').trim();
                    if !clean.is_empty() {
                        out.push((
                            format!("Heading {hl}: {clean} (p. {pg})"),
                            format!("(see Section \u{201C}{clean}\u{201D}, p. {pg})"),
                        ));
                    }
                }
                for (bm, _) in extract_bookmarks(text) {
                    out.push((
                        format!("Bookmark #{bm} (p. {pg})"),
                        format!("(see #{bm}, p. {pg})"),
                    ));
                }
            }
            DocBlock::Table(t) => {
                tables += 1;
                let name = match t.caption.trim() {
                    "" => format!("Table {tables}"),
                    named => named.to_owned(),
                };
                out.push((
                    format!("Table: {name} (p. {pg})"),
                    format!("(see {name}, p. {pg})"),
                ));
            }
            DocBlock::Image { caption, .. } if !caption.trim().is_empty() => {
                out.push((
                    format!("Figure: {caption} (p. {pg})"),
                    format!("(see {caption}, p. {pg})"),
                ));
            }
            DocBlock::Equation {
                caption, numbered, ..
            } => {
                if *numbered {
                    eq_n += 1;
                }
                let lbl = if caption.trim().is_empty() {
                    format!("Equation ({eq_n})")
                } else {
                    caption.clone()
                };
                out.push((format!("{lbl} (p. {pg})"), format!("(see {lbl}, p. {pg})")));
            }
            _ => {}
        }
    }
    out
}

/// Generates a legal/academic Table of Authorities from `[toa:Citation]` markers (`References > Table of Authorities`).
pub fn generate_table_of_authorities(text: &str) -> String {
    let mut map: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let mut rest = line;
        while let Some(pos) = rest.find("[toa:") {
            let after = &rest[pos + 5..];
            if let Some(end) = after.find(']') {
                let cite = after[..end].trim();
                if !cite.is_empty() {
                    map.entry(cite).or_default().push(i + 1);
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    if map.is_empty() {
        return "Table of Authorities\n(No citations marked — use References › Mark Citation)"
            .to_owned();
    }
    let mut out = String::from("Table of Authorities\n");
    for (cite, lines) in map {
        let _ = write!(out, "  {cite} ………… ");
        for (k, ln) in lines.into_iter().enumerate() {
            if k > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "l.{ln}");
        }
        out.push('\n');
    }
    out
}

/// Builds a formatted Envelope or Mailing Label block (`Mailings > Envelopes / Labels`).
pub fn envelope_text(sender: &str, recipient: &str) -> String {
    format!(
        "{}\n\n\t\t\t{}\n",
        sender.trim(),
        recipient.trim().replace('\n', "\n\t\t\t")
    )
}

// ============================================================================
// 13. View Modes, Style Sets, Helpers & Persisted WordDocumentData
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocViewMode {
    #[default]
    PrintLayout,
    WebLayout,
    ReadMode,
    Outline,
    Draft,
}

/// Curated MS Word 2026 Document Theme palettes (`Design > Themes / Colors`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocTheme {
    #[default]
    Office,
    Swiss,
    Editorial,
    Botanical,
    Slate,
    Monochrome,
}

impl DocTheme {
    pub const ALL: [Self; 6] = [
        Self::Office,
        Self::Swiss,
        Self::Editorial,
        Self::Botanical,
        Self::Slate,
        Self::Monochrome,
    ];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Office => "Office",
            Self::Swiss => "Swiss",
            Self::Editorial => "Editorial",
            Self::Botanical => "Botanical",
            Self::Slate => "Slate",
            Self::Monochrome => "Monochrome",
        }
    }
    #[inline]
    pub const fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Office => ([31, 78, 140], [0, 122, 255]),
            Self::Swiss => ([24, 24, 27], [220, 38, 38]),
            Self::Editorial => ([110, 44, 34], [180, 83, 56]),
            Self::Botanical => ([38, 88, 62], [68, 138, 98]),
            Self::Slate => ([44, 62, 86], [76, 118, 168]),
            Self::Monochrome => ([24, 24, 28], [96, 96, 104]),
        }
    }

    /// The colour a built-in style colour takes under this theme. Documents store the Office
    /// colours, which is how styles are recognised, so themes are applied when drawing and
    /// exporting. Colours picked by hand are returned unchanged.
    pub fn tint(self, color: u32) -> u32 {
        use crate::engine::styles::ParaStyle;
        if self == Self::Office || color == 0 {
            return color;
        }
        let is = |st: ParaStyle| color == st.signature().color;
        let (head, accent) = self.colors();
        if is(ParaStyle::Heading(1)) {
            crate::engine::richtext::rgb_u32(head)
        } else if is(ParaStyle::Heading(2)) {
            crate::engine::richtext::rgb_u32(accent)
        } else if [3, 4, 5].into_iter().any(|n| is(ParaStyle::Heading(n))) {
            // Lower headings and the subtitle sit between the heading colour and grey.
            crate::engine::richtext::rgb_u32(head.map(|c| ((u16::from(c) * 3 + 120 * 2) / 5) as u8))
        } else {
            color
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocStyleSet {
    #[default]
    Modern,
    Academic,
    Editorial,
    Minimal,
    Swiss,
}

impl DocStyleSet {
    pub const ALL: [Self; 5] = [
        Self::Modern,
        Self::Academic,
        Self::Editorial,
        Self::Minimal,
        Self::Swiss,
    ];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Modern => "Modern",
            Self::Academic => "Academic",
            Self::Editorial => "Editorial",
            Self::Minimal => "Minimal",
            Self::Swiss => "Swiss",
        }
    }
    #[inline]
    pub const fn defaults(self) -> (u8, f32, f32, [f32; 4]) {
        match self {
            Self::Modern => (11, 1.15, 8.0, [25.4; 4]),
            Self::Academic => (12, 2.0, 0.0, [25.4; 4]),
            Self::Editorial => (11, 1.4, 10.0, [28.0, 32.0, 28.0, 32.0]),
            Self::Minimal => (11, 1.25, 6.0, [20.0; 4]),
            Self::Swiss => (10, 1.2, 6.0, [18.0, 20.0, 18.0, 20.0]),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditingMode {
    #[default]
    Editing,
    Reviewing,
    Viewing,
}

impl EditingMode {
    pub const ALL: [Self; 3] = [Self::Editing, Self::Reviewing, Self::Viewing];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Editing => "Editing",
            Self::Reviewing => "Reviewing",
            Self::Viewing => "Viewing",
        }
    }
}

#[allow(dead_code)]
pub fn table_of_figures_text(text: &str) -> String {
    let mut out = String::from("\nTable of Figures\n");
    let mut found = false;
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.starts_with("Figure ") || t.starts_with("Table ") || t.starts_with("Equation ") {
            let _ = writeln!(out, "{t}  (line {})", i + 1);
            found = true;
        }
    }
    if !found {
        out.push_str("(No captions found — use References › Insert Caption)\n");
    }
    out
}

pub fn generate_index_text(text: &str) -> String {
    let mut map: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let mut rest = line;
        while let Some(pos) = rest.find("[index:") {
            let after = &rest[pos + 7..];
            if let Some(end) = after.find(']') {
                let term = after[..end].trim();
                if !term.is_empty() {
                    map.entry(term).or_default().push(i + 1);
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    if map.is_empty() {
        return "\nIndex\n(No marked entries — use References › Mark Entry)\n".to_owned();
    }
    let mut out = String::from("\nIndex\n");
    for (term, lines) in map {
        let _ = write!(out, "  {term} ………… ");
        for (k, n) in lines.into_iter().enumerate() {
            if k > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "l.{n}");
        }
        out.push('\n');
    }
    out
}

pub fn extract_bookmarks(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut char_pos = 0usize;
    for line in text.split_inclusive('\n') {
        if let Some(pos) = line.find("[#") {
            let after = &line[pos + 2..];
            if let Some(end) = after.find(']') {
                let name = after[..end].trim();
                if !name.is_empty() {
                    out.push((name.to_owned(), char_pos + line[..pos].chars().count()));
                }
            }
        }
        char_pos += line.chars().count();
    }
    out
}

pub fn sort_lines_alpha(slice: &str, ascending: bool) -> String {
    let mut lines: Vec<&str> = slice.lines().collect();
    lines.sort_by(|a, b| {
        let ord = cmp_ascii_icase(a.trim(), b.trim());
        if ascending { ord } else { ord.reverse() }
    });
    lines.join("\n")
}

pub fn lookup_synonyms(word: &str) -> &'static [&'static str] {
    match word.trim().to_ascii_lowercase().as_str() {
        "important" | "vital" => &[
            "crucial",
            "essential",
            "significant",
            "pivotal",
            "key",
            "critical",
        ],
        "big" | "large" | "huge" => &[
            "substantial",
            "extensive",
            "considerable",
            "major",
            "vast",
            "immense",
        ],
        "small" | "tiny" => &["compact", "minimal", "modest", "concise", "subtle", "minor"],
        "good" | "great" => &[
            "effective",
            "strong",
            "reliable",
            "solid",
            "compelling",
            "beneficial",
        ],
        "bad" | "poor" => &[
            "flawed",
            "weak",
            "adverse",
            "inadequate",
            "problematic",
            "suboptimal",
        ],
        "fast" | "quick" | "rapid" => &[
            "swift",
            "responsive",
            "immediate",
            "efficient",
            "brisk",
            "prompt",
        ],
        "slow" => &["gradual", "deliberate", "sluggish", "measured", "delayed"],
        "show" | "shows" | "shown" => &[
            "demonstrate",
            "illustrate",
            "reveal",
            "indicate",
            "highlight",
            "display",
        ],
        "make" | "create" | "build" => &[
            "construct",
            "produce",
            "develop",
            "generate",
            "establish",
            "compose",
        ],
        "use" | "using" | "used" => &["utilize", "employ", "apply", "adopt", "operate", "harness"],
        "change" | "changed" => &[
            "modify",
            "transform",
            "adjust",
            "refine",
            "shift",
            "revise",
            "alter",
        ],
        "think" | "believe" => &[
            "consider", "conclude", "propose", "evaluate", "assess", "reason",
        ],
        "help" | "helps" => &[
            "assist",
            "support",
            "facilitate",
            "enable",
            "contribute",
            "aid",
        ],
        "problem" | "issue" => &[
            "challenge",
            "obstacle",
            "constraint",
            "limitation",
            "difficulty",
            "concern",
        ],
        "result" | "results" => &[
            "outcome",
            "finding",
            "consequence",
            "effect",
            "conclusion",
            "output",
        ],
        "new" | "novel" => &[
            "modern",
            "recent",
            "emerging",
            "contemporary",
            "fresh",
            "original",
        ],
        "old" | "ancient" => &[
            "earlier",
            "prior",
            "legacy",
            "established",
            "traditional",
            "historic",
        ],
        "clear" | "clearly" => &[
            "lucid",
            "explicit",
            "transparent",
            "coherent",
            "precise",
            "plain",
        ],
        "hard" | "difficult" => &[
            "challenging",
            "demanding",
            "complex",
            "rigorous",
            "arduous",
            "tough",
        ],
        "easy" | "simple" => &[
            "straightforward",
            "accessible",
            "effortless",
            "plain",
            "direct",
            "basic",
        ],
        "many" | "much" => &[
            "numerous", "several", "multiple", "diverse", "abundant", "frequent",
        ],
        "few" | "rare" => &["scarce", "limited", "sparse", "occasional", "minimal"],
        "start" | "begin" => &[
            "initiate",
            "commence",
            "launch",
            "establish",
            "open",
            "embark",
        ],
        "end" | "finish" | "stop" => &[
            "conclude",
            "complete",
            "finalize",
            "terminate",
            "resolve",
            "halt",
        ],
        "increase" | "grow" | "raise" => &[
            "expand",
            "boost",
            "elevate",
            "accelerate",
            "amplify",
            "rise",
        ],
        "decrease" | "reduce" | "lower" => &[
            "diminish", "curtail", "minimize", "decline", "trim", "lessen",
        ],
        "improve" | "enhance" => &[
            "strengthen",
            "refine",
            "upgrade",
            "advance",
            "optimize",
            "elevate",
        ],
        "explain" | "describe" => &[
            "clarify",
            "outline",
            "detail",
            "define",
            "elaborate",
            "summarize",
        ],
        "find" | "discover" => &[
            "identify",
            "locate",
            "detect",
            "uncover",
            "determine",
            "observe",
        ],
        "fix" | "solve" | "repair" => &[
            "resolve", "correct", "remedy", "address", "restore", "rectify",
        ],
        "check" | "verify" | "test" => &[
            "validate", "confirm", "inspect", "audit", "examine", "assess",
        ],
        "keep" | "save" | "hold" => &[
            "retain",
            "preserve",
            "maintain",
            "store",
            "safeguard",
            "protect",
        ],
        "remove" | "delete" | "drop" => {
            &["eliminate", "discard", "omit", "clear", "exclude", "erase"]
        }
        "give" | "provide" => &["supply", "offer", "deliver", "present", "furnish", "grant"],
        "get" | "obtain" | "receive" => {
            &["acquire", "gain", "retrieve", "secure", "collect", "fetch"]
        }
        "need" | "require" => &["demand", "necessitate", "call for", "depend on", "warrant"],
        "plan" | "design" => &[
            "scheme",
            "strategy",
            "blueprint",
            "outline",
            "propose",
            "architect",
        ],
        "method" | "approach" => &[
            "technique",
            "procedure",
            "strategy",
            "process",
            "mechanism",
            "way",
        ],
        "idea" | "concept" => &[
            "notion",
            "proposal",
            "insight",
            "principle",
            "hypothesis",
            "theme",
        ],
        "fact" | "truth" => &[
            "evidence",
            "reality",
            "finding",
            "observation",
            "detail",
            "record",
        ],
        "reason" | "cause" => &["basis", "factor", "ground", "rationale", "origin", "driver"],
        "part" | "piece" | "section" => &[
            "component",
            "element",
            "segment",
            "portion",
            "unit",
            "module",
        ],
        "whole" | "entire" | "full" => &["complete", "total", "comprehensive", "overall", "intact"],
        "main" | "primary" => &[
            "principal",
            "central",
            "dominant",
            "leading",
            "chief",
            "core",
        ],
        "strong" | "powerful" => &[
            "robust",
            "resilient",
            "potent",
            "solid",
            "decisive",
            "durable",
        ],
        "weak" | "fragile" => &[
            "frail",
            "limited",
            "vulnerable",
            "tenuous",
            "faint",
            "unstable",
        ],
        "safe" | "secure" => &[
            "protected",
            "reliable",
            "stable",
            "guarded",
            "sound",
            "trusted",
        ],
        "risk" | "danger" => &[
            "hazard",
            "exposure",
            "threat",
            "uncertainty",
            "vulnerability",
        ],
        "correct" | "right" | "true" => &[
            "accurate", "exact", "valid", "proper", "precise", "verified",
        ],
        "wrong" | "false" => &[
            "incorrect",
            "inaccurate",
            "invalid",
            "erroneous",
            "mistaken",
        ],
        "same" | "equal" => &[
            "identical",
            "equivalent",
            "consistent",
            "uniform",
            "matching",
        ],
        "different" | "distinct" => &[
            "separate",
            "varied",
            "diverse",
            "alternative",
            "contrasting",
        ],
        "similar" | "alike" => &[
            "comparable",
            "analogous",
            "parallel",
            "related",
            "equivalent",
        ],
        "short" | "brief" => &[
            "concise",
            "compact",
            "succinct",
            "terse",
            "summary",
            "abbreviated",
        ],
        "long" | "lengthy" => &[
            "extended",
            "prolonged",
            "detailed",
            "extensive",
            "expansive",
        ],
        "first" | "initial" => &["opening", "earliest", "preliminary", "primary", "baseline"],
        "last" | "final" => &["closing", "concluding", "ultimate", "terminal", "latest"],
        "next" | "following" => &["subsequent", "upcoming", "ensuing", "adjacent", "later"],
        "often" | "frequently" => &[
            "regularly",
            "repeatedly",
            "commonly",
            "routinely",
            "habitually",
        ],
        "always" => &["consistently", "constantly", "invariably", "continually"],
        "never" => &["rarely", "seldom", "at no time", "not once"],
        "however" | "but" => &["nevertheless", "yet", "still", "conversely", "nonetheless"],
        "therefore" | "thus" => &["consequently", "hence", "accordingly", "as a result", "so"],
        "because" | "since" => &["as", "given that", "owing to", "due to"],
        "also" | "too" => &[
            "additionally",
            "furthermore",
            "moreover",
            "likewise",
            "besides",
        ],
        "example" | "case" => &["instance", "illustration", "sample", "specimen", "scenario"],
        "goal" | "aim" | "target" => &["objective", "purpose", "intent", "milestone", "ambition"],
        "work" | "task" | "job" => &[
            "effort",
            "assignment",
            "activity",
            "project",
            "duty",
            "function",
        ],
        "team" | "group" => &["unit", "crew", "cohort", "panel", "collective", "assembly"],
        "ask" | "question" => &["inquire", "query", "request", "prompt", "investigate"],
        "answer" | "reply" => &[
            "respond",
            "response",
            "solution",
            "clarification",
            "feedback",
        ],
        "write" | "draft" => &["compose", "author", "record", "document", "note", "prepare"],
        "read" | "review" => &["examine", "inspect", "study", "scan", "peruse", "survey"],
        "compare" => &["contrast", "weigh", "benchmark", "evaluate", "match"],
        "combine" | "merge" => &["integrate", "unite", "consolidate", "blend", "fuse", "join"],
        "split" | "separate" => &["divide", "partition", "detach", "segregate", "break apart"],
        "measure" | "count" => &[
            "quantify",
            "gauge",
            "estimate",
            "evaluate",
            "calculate",
            "score",
        ],
        "value" | "worth" => &["merit", "benefit", "importance", "utility", "significance"],
        "cost" | "price" => &[
            "expense",
            "fee",
            "charge",
            "outlay",
            "budget",
            "expenditure",
        ],
        "time" | "period" => &["duration", "interval", "span", "phase", "window", "stage"],
        "place" | "location" => &["site", "position", "spot", "area", "region", "setting"],
        "number" | "amount" => &["quantity", "count", "total", "volume", "figure", "measure"],
        "data" | "info" | "information" => &[
            "details", "records", "figures", "evidence", "content", "metrics",
        ],
        "system" | "tool" => &["framework", "platform", "mechanism", "utility", "structure"],
        "error" | "bug" | "mistake" => &["defect", "fault", "flaw", "oversight", "lapse", "glitch"],
        "limit" | "bound" => &[
            "cap",
            "threshold",
            "constraint",
            "boundary",
            "ceiling",
            "restriction",
        ],
        "rule" | "policy" => &[
            "guideline",
            "standard",
            "requirement",
            "regulation",
            "principle",
        ],
        "allow" | "permit" => &["enable", "authorize", "grant", "admit", "accommodate"],
        "prevent" | "avoid" => &[
            "avert", "block", "deter", "preclude", "prohibit", "mitigate",
        ],
        "include" | "contain" => &["incorporate", "encompass", "comprise", "cover", "hold"],
        "support" | "back" => &[
            "endorse",
            "sustain",
            "reinforce",
            "uphold",
            "assist",
            "confirm",
        ],
        "suggest" | "recommend" => &["propose", "advise", "indicate", "imply", "advocate"],
        "confirm" | "prove" => &[
            "establish",
            "verify",
            "demonstrate",
            "validate",
            "corroborate",
        ],
        "note" | "mention" => &[
            "observe",
            "remark",
            "state",
            "point out",
            "highlight",
            "cite",
        ],
        "report" | "document" => &["record", "account", "summary", "brief", "statement", "log"],
        _ => &[],
    }
}

pub const QUICK_SYMBOLS: &[(&str, &str)] = &[
    // Legal & typographic
    ("©", "Copyright"),
    ("®", "Registered"),
    ("™", "Trademark"),
    ("§", "Section"),
    ("¶", "Pilcrow"),
    ("†", "Dagger"),
    ("‡", "Double dagger"),
    ("—", "Em dash"),
    ("–", "En dash"),
    ("…", "Ellipsis"),
    ("•", "Bullet"),
    ("·", "Middle dot"),
    ("‹", "Left guillemet"),
    ("›", "Right guillemet"),
    ("«", "Double left quote"),
    ("»", "Double right quote"),
    ("°", "Degree"),
    ("′", "Prime / feet"),
    ("″", "Double prime / inches"),
    ("№", "Numero sign"),
    // Currency
    ("€", "Euro"),
    ("£", "Pound"),
    ("¥", "Yen"),
    ("¢", "Cent"),
    ("₹", "Rupee"),
    ("₩", "Won"),
    ("CHF", "Swiss franc"),
    ("₿", "Bitcoin"),
    // Math & logic
    ("±", "Plus-minus"),
    ("∓", "Minus-plus"),
    ("≠", "Not equal"),
    ("≈", "Approximately"),
    ("≡", "Identical"),
    ("≤", "Less/equal"),
    ("≥", "Greater/equal"),
    ("≪", "Much less"),
    ("≫", "Much greater"),
    ("×", "Multiply"),
    ("÷", "Divide"),
    ("√", "Square root"),
    ("∞", "Infinity"),
    ("∑", "Summation"),
    ("∏", "Product"),
    ("∫", "Integral"),
    ("∂", "Partial derivative"),
    ("∇", "Nabla / gradient"),
    ("∀", "For all"),
    ("∃", "There exists"),
    ("∈", "Element of"),
    ("∉", "Not element of"),
    ("⊂", "Subset of"),
    ("∩", "Intersection"),
    ("∪", "Union"),
    ("∅", "Empty set"),
    ("∧", "Logical AND"),
    ("∨", "Logical OR"),
    ("¬", "Logical NOT"),
    ("∴", "Therefore"),
    ("∵", "Because"),
    ("⊥", "Perpendicular"),
    ("∥", "Parallel"),
    // Arrows
    ("→", "Right arrow"),
    ("←", "Left arrow"),
    ("↑", "Up arrow"),
    ("↓", "Down arrow"),
    ("↔", "Double arrow"),
    ("⇒", "Implies"),
    ("⇔", "If and only if"),
    // Greek letters
    ("α", "Alpha"),
    ("β", "Beta"),
    ("γ", "Gamma"),
    ("δ", "Delta (lower)"),
    ("Δ", "Delta"),
    ("ε", "Epsilon"),
    ("θ", "Theta"),
    ("λ", "Lambda"),
    ("μ", "Micro / Mu"),
    ("π", "Pi"),
    ("σ", "Sigma"),
    ("ω", "Omega (lower)"),
    ("Ω", "Ohm / Omega"),
];

/// A paragraph style with a name of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnStyle {
    pub name: String,
    pub look: CharStyle,
    pub props: ParaProps,
}

/// What a file says about itself, as under File > Info in Word.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub remarks: String,
}

impl About {
    pub fn is_empty(&self) -> bool {
        [&self.author, &self.subject, &self.keywords, &self.remarks]
            .iter()
            .all(|s| s.trim().is_empty())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WordDocumentData {
    /// Styles the reader made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_styles: Vec<OwnStyle>,
    #[serde(default, skip_serializing_if = "About::is_empty")]
    pub about: About,
    #[serde(default)]
    pub theme: DocTheme,
    pub style_set: DocStyleSet,
    pub citation_style: CitationStyle,
    pub sources: Vec<CitationSource>,
    pub comments: Vec<DocComment>,
    pub track_changes: bool,
    pub markup_mode: MarkupMode,
    pub baseline_text: Option<String>,
    /// The same as blocks, so that a rejected deletion comes back with its looks. Kept only while
    /// changes are tracked; without it, or if it does not fit the text, only the words are known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub baseline_blocks: Vec<DocBlock>,
    pub read_only: bool,
    pub mail_csv: String,
    pub para_props: BTreeMap<usize, ParaProps>,
    pub tables: Vec<DocTable>,
    pub objects: Vec<DocEmbeddedObject>,
    /// Unified Native Block-Flow Document Tree (every paragraph carries its own per-character `AttrRuns`!).
    pub blocks: Vec<DocBlock>,
    /// What pictures show, for those who cannot see them, by the picture's file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub alts: BTreeMap<String, String>,
    /// Lossless third-party OOXML parts preserved across `.docx` import/export round-trips.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub passthrough_parts: BTreeMap<String, Vec<u8>>,
    pub next_id: u32,
}

impl WordDocumentData {
    pub fn is_default(&self) -> bool {
        self.own_styles.is_empty()
            && self.about.is_empty()
            && self.theme == DocTheme::Office
            && self.style_set == DocStyleSet::Modern
            && self.passthrough_parts.is_empty()
            && self.alts.is_empty()
            && self.citation_style == CitationStyle::Apa7
            && self.sources.is_empty()
            && self.comments.is_empty()
            && !self.track_changes
            && self.markup_mode == MarkupMode::AllMarkup
            && self.baseline_text.is_none()
            && !self.read_only
            && self.mail_csv.is_empty()
            && self.para_props.is_empty()
            && self.tables.is_empty()
            && self.objects.is_empty()
            && self.blocks.is_empty()
    }

    pub fn alloc_id(&mut self) -> u32 {
        self.next_id = self.next_id.max(1) + 1;
        self.next_id
    }

    /// Hydrates `blocks` from `flow_text` + `flow_attrs` + legacy tables/objects, preserving every per-character style run!
    pub fn ensure_blocks_with_attrs(&mut self, flow_text: &str, flow_attrs: &[(u32, CharStyle)]) {
        if !self.blocks.is_empty() {
            return;
        }
        let total_chars = char_len(flow_text);
        let flat_attrs = decode_runs(flow_attrs, total_chars);
        let mut cursor = 0usize;
        for (idx, line) in flow_text.split('\n').enumerate() {
            let line_chars = char_len(line);
            let slice_end = (cursor + line_chars).min(flat_attrs.len());
            let runs = if cursor < slice_end {
                encode_runs(&flat_attrs[cursor..slice_end])
            } else {
                Vec::new()
            };
            cursor = (cursor + line_chars + 1).min(flat_attrs.len());

            if line.contains('\x0C') || line.trim() == "────────────────────────────────────────"
            {
                let id = self.alloc_id();
                self.blocks.push(DocBlock::PageBreak { id });
                continue;
            }
            let id = self.alloc_id();
            let props = self.para_props.get(&idx).cloned().unwrap_or_default();
            self.blocks.push(DocBlock::Paragraph {
                id,
                text: line.to_owned(),
                runs,
                props,
            });
        }
        if self.blocks.is_empty() {
            let id = self.alloc_id();
            self.blocks.push(DocBlock::Paragraph {
                id,
                text: String::new(),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
        }
        for mut tbl in std::mem::take(&mut self.tables) {
            tbl.ensure_grid_invariants();
            self.blocks.push(DocBlock::Table(tbl));
        }
        for obj in std::mem::take(&mut self.objects) {
            match obj.kind {
                DocEmbeddedKind::Image {
                    asset_key,
                    width_pct,
                    caption,
                } => {
                    self.blocks.push(DocBlock::Image {
                        id: obj.id,
                        asset_key,
                        width_pct,
                        align: 1,
                        wrap: ImageWrap::Inline,
                        side_note: String::new(),
                        caption,
                    });
                }
                DocEmbeddedKind::Equation {
                    latex,
                    caption,
                    numbered,
                } => {
                    self.blocks.push(DocBlock::Equation {
                        id: obj.id,
                        latex,
                        caption,
                        numbered,
                    });
                }
            }
        }
    }

    pub fn ensure_blocks(&mut self, flow_text: &str) {
        self.ensure_blocks_with_attrs(flow_text, &[]);
    }

    /// Projects `blocks` back to flat `(flow_text, flat_attrs)` preserving per-character `CharStyle` runs!
    pub fn flatten_blocks_with_attrs(&self) -> (String, Vec<CharStyle>) {
        let mut out = String::with_capacity(self.blocks.len() * 64);
        let mut attrs = Vec::with_capacity(self.blocks.len() * 64);
        let mut first = true;
        for blk in &self.blocks {
            if !first {
                out.push('\n');
                attrs.push(CharStyle::default());
            }
            first = false;
            blk.flatten_into(&mut out, &mut attrs);
        }
        (out, attrs)
    }

    /// The block holding character `pos` of the flattened text, and the offset inside it.
    pub fn block_at_char(&self, pos: usize) -> Option<(usize, usize)> {
        let (mut text, mut attrs) = (String::new(), Vec::new());
        let mut start = 0usize;
        for (bi, blk) in self.blocks.iter().enumerate() {
            text.clear();
            attrs.clear();
            blk.flatten_into(&mut text, &mut attrs);
            if pos <= start + attrs.len() {
                return Some((bi, pos.saturating_sub(start)));
            }
            start += attrs.len() + 1;
        }
        None
    }

    /// Whether a paragraph is a generated listing (contents, figures, index, authorities, references).
    pub fn is_listing(text: &str) -> bool {
        text.split_once('\n').is_some_and(|(head, _)| {
            matches!(
                head,
                "Table of Contents"
                    | "Table of Figures"
                    | "Index"
                    | "Table of Authorities"
                    | "References"
            )
        })
    }

    /// Applies corrections found in the flattened text to the paragraphs they came from, so
    /// tables, pictures and formatting stay as they are. Each fix is a byte range, the text
    /// expected there and its replacement. Returns how many were applied.
    pub fn apply_text_fixes(
        &mut self,
        flow_text: &str,
        fixes: &[(std::ops::Range<usize>, &str, &str)],
    ) -> usize {
        let mut order: Vec<_> = fixes.iter().collect();
        order.sort_by_key(|f| std::cmp::Reverse(f.0.start));
        let mut applied = 0;
        for (range, original, replacement) in order {
            if flow_text.get(range.clone()) != Some(*original) {
                continue;
            }
            let Some((bi, a)) = self.block_at_char(char_len(&flow_text[..range.start])) else {
                continue;
            };
            let Some(DocBlock::Paragraph { text, runs, .. }) = self.blocks.get_mut(bi) else {
                continue;
            };
            let n = char_len(original);
            if !text.chars().skip(a).take(n).eq(original.chars()) {
                continue;
            }
            let mut attrs = decode_runs(runs, char_len(text));
            let style = attrs.get(a).copied().unwrap_or_default();
            crate::engine::richtext::replace_range(text, &mut attrs, a, a + n, replacement, style);
            *runs = encode_runs(&attrs);
            applied += 1;
        }
        applied
    }

    pub fn flatten_blocks_to_flow(&self) -> String {
        self.flatten_blocks_with_attrs().0
    }

    /// Inserts a generated listing (contents, figures, index, authorities), or refreshes the one that
    /// already starts with the same heading line. Returns the listing's block index.
    pub fn upsert_listing(&mut self, after_idx: usize, body: &str) -> usize {
        let header = body.lines().next().unwrap_or_default();
        if let Some(bi) = self.listing_index(header)
            && let DocBlock::Paragraph { text, runs, .. } = &mut self.blocks[bi]
        {
            *text = body.to_owned();
            runs.clear();
            return bi;
        }
        let id = self.alloc_id();
        self.insert_block_after(
            after_idx,
            DocBlock::Paragraph {
                id,
                text: body.to_owned(),
                runs: Vec::new(),
                props: ParaProps::default(),
            },
        )
    }

    fn listing_index(&self, header: &str) -> Option<usize> {
        self.blocks.iter().position(|b| {
            matches!(b, DocBlock::Paragraph { text, .. }
                if text.split_once('\n').is_some_and(|(head, _)| head == header))
        })
    }

    /// Renumber captions and refresh any existing Table of Contents, Table of Figures,
    /// and References blocks with live page numbers and the active citation style.
    /// Returns `true` if any block changed.
    pub fn refresh_generated_blocks(&mut self, meta: &FlowMeta, setup: &PageSetup) -> bool {
        let mut changed = renumber_captions(&mut self.blocks) > 0;
        if let Some(bi) = self.listing_index("Table of Contents") {
            let next = build_toc_with_pages(&self.blocks, meta, setup);
            if !next.is_empty()
                && let DocBlock::Paragraph { text, runs, .. } = &mut self.blocks[bi]
                && *text != next
            {
                *text = next;
                runs.clear();
                changed = true;
            }
        }
        if let Some(bi) = self.listing_index("Table of Figures") {
            let next = build_table_of_figures_with_pages(&self.blocks, meta, setup);
            if let DocBlock::Paragraph { text, runs, .. } = &mut self.blocks[bi]
                && *text != next
            {
                *text = next;
                runs.clear();
                changed = true;
            }
        }
        if !self.sources.is_empty()
            && let Some(bi) = self.listing_index("References")
        {
            let next = format_bibliography(&self.sources, self.citation_style)
                .trim()
                .to_owned();
            if !next.is_empty()
                && let DocBlock::Paragraph { text, runs, .. } = &mut self.blocks[bi]
                && *text != next
            {
                *text = next;
                runs.clear();
                changed = true;
            }
        }
        changed
    }

    /// Create or update a named style in `own_styles` and apply it to every paragraph bound to `style_id`.
    /// Returns the number of paragraphs updated.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn update_own_style_and_apply(
        &mut self,
        name: &str,
        look: CharStyle,
        props: ParaProps,
    ) -> usize {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return 0;
        }
        let mut stored_props = props;
        stored_props.style_id = Some(trimmed.to_owned());
        if let Some(existing) = self.own_styles.iter_mut().find(|s| s.name == trimmed) {
            existing.look = look;
            existing.props = stored_props.clone();
        } else {
            self.own_styles.push(OwnStyle {
                name: trimmed.to_owned(),
                look,
                props: stored_props.clone(),
            });
        }
        let mut updated = 0usize;
        for blk in &mut self.blocks {
            if let DocBlock::Paragraph {
                text,
                runs,
                props: pp,
                ..
            } = blk
                && pp.style_id.as_deref() == Some(trimmed)
            {
                let n = char_len(text);
                if n > 0 {
                    let mut looks = vec![look; n];
                    for c in &mut looks {
                        c.flags = look.flags;
                    }
                    *runs = encode_runs(&looks);
                }
                *pp = stored_props.clone();
                updated += 1;
            }
        }
        updated
    }

    /// `flow_text` with an existing listing blanked out, so refreshing it does not list itself.
    pub fn text_without_listing(&self, flow_text: &str, header: &str) -> String {
        match self.listing_index(header).map(|bi| &self.blocks[bi]) {
            Some(DocBlock::Paragraph { text, .. }) => {
                flow_text.replacen(text.as_str(), &"\n".repeat(text.matches('\n').count()), 1)
            }
            _ => flow_text.to_owned(),
        }
    }

    pub fn insert_block_after(&mut self, after_idx: usize, block: DocBlock) -> usize {
        let at = (after_idx + 1).min(self.blocks.len());
        self.blocks.insert(at, block);
        at
    }

    pub fn move_block(&mut self, idx: usize, delta: isize) -> Option<usize> {
        let target = idx as isize + delta;
        if idx < self.blocks.len() && target >= 0 && (target as usize) < self.blocks.len() {
            let t = target as usize;
            self.blocks.swap(idx, t);
            Some(t)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordDrawer {
    None,
    Comments,
    Reviewing,
    Accessibility,
    Sources,
    MailMerge,
    Compare,
    Thesaurus,
    Paragraph,
    CrossRef,
    Envelopes,
}

#[derive(Clone, Debug)]
pub struct WordCraftState {
    pub view_mode: DocViewMode,
    pub editing_mode: EditingMode,
    pub active_block_idx: usize,
    pub active_sel: (usize, usize),
    /// Multi-block Shift+Click selection `(start_block, end_block)`.
    pub block_range_sel: Option<(usize, usize)>,
    /// True character-level cross-paragraph mouse drag selection.
    pub cross_sel: Option<CrossBlockSelection>,
    /// Active drag start `(block_idx, char_offset)` while primary mouse button is held across paragraphs.
    pub drag_origin: Option<(usize, usize)>,
    pub mail_filter_query: String,
    pub mail_sort_col: Option<usize>,
    pub mail_sort_asc: bool,
    pub active_comment_nav: usize,
    pub active_change_nav: usize,
    pub typing_style: Option<CharStyle>,
    pub focus_block_req: Option<(usize, usize)>,
    pub last_type_snap_t: f64,
    pub side_by_side: bool,
    pub split_pane: bool,
    pub list_scheme: ListScheme,
    pub envelope_sender: String,
    pub envelope_recipient: String,
    pub block_undo: std::collections::VecDeque<(Vec<DocBlock>, usize)>,
    pub block_redo: Vec<(Vec<DocBlock>, usize)>,
    pub collapsed_outline_ids: Vec<u32>,
    pub focus_mode: bool,
    pub show_ruler: bool,
    pub show_gridlines: bool,
    pub show_nav_pane: bool,
    pub show_invisibles: bool,
    pub smart_autoformat: bool,
    pub drawer: WordDrawer,
    pub format_painter: Option<CharStyle>,
    pub draft_src_author: String,
    pub draft_src_title: String,
    pub draft_src_year: String,
    pub draft_src_pub: String,
    pub draft_comment: String,
    /// The comment that is being answered, and the answer.
    pub draft_reply: Option<(u32, String)>,
    /// A link that is being written: its words, its address, and the characters it replaces.
    pub draft_link: Option<(String, String, usize, (usize, usize))>,
    pub comment_places: CommentPlaces,
    pub list_counts: ListCounts,
    pub compare_text: String,
    /// The blocks and pictures of the file `compare_text` was read from.
    pub compare_file: Option<std::sync::Arc<(Vec<DocBlock>, NotebookAssets)>>,
    /// Changes since the tracked baseline, and against `compare_text`.
    pub review_cache: CompareCache,
    pub compare_cache: CompareCache,
    pub mail_table: MailMergeTable,
    pub mail_preview: bool,
    pub mail_record: usize,
    pub hf_editor_open: bool,
    pub thesaurus_word: String,
    /// Coalescing clock for `push_block_undo` so rapid typing inside one block avoids cloning
    /// the full `Vec<DocBlock>` on every keystroke.
    last_undo_at: Option<std::time::Instant>,
    last_undo_block: usize,
    last_undo_len: usize,
}

impl Default for WordCraftState {
    fn default() -> Self {
        Self {
            view_mode: DocViewMode::PrintLayout,
            editing_mode: EditingMode::Editing,
            active_block_idx: 0,
            active_sel: (0, 0),
            block_range_sel: None,
            cross_sel: None,
            drag_origin: None,
            mail_filter_query: String::new(),
            mail_sort_col: None,
            mail_sort_asc: true,
            active_comment_nav: 0,
            active_change_nav: 0,
            typing_style: None,
            focus_block_req: None,
            last_type_snap_t: 0.0,
            side_by_side: false,
            split_pane: false,
            list_scheme: ListScheme::Decimal,
            envelope_sender: "Your Name\nStreet 1\n8000 Zürich".to_owned(),
            envelope_recipient: "Recipient Name\nCompany\nCity".to_owned(),
            block_undo: std::collections::VecDeque::new(),
            block_redo: Vec::new(),
            collapsed_outline_ids: Vec::new(),
            focus_mode: false,
            show_ruler: true,
            show_gridlines: false,
            show_nav_pane: false,
            show_invisibles: false,
            smart_autoformat: true,
            drawer: WordDrawer::None,
            format_painter: None,
            draft_src_author: String::new(),
            draft_src_title: String::new(),
            draft_src_year: String::new(),
            draft_src_pub: String::new(),
            draft_comment: String::new(),
            draft_reply: None,
            draft_link: None,
            comment_places: CommentPlaces::default(),
            list_counts: ListCounts::default(),
            compare_text: String::new(),
            compare_file: None,
            review_cache: CompareCache::default(),
            compare_cache: CompareCache::default(),
            mail_table: MailMergeTable::sample(),
            mail_preview: false,
            mail_record: 0,
            hf_editor_open: false,
            thesaurus_word: String::new(),
            last_undo_at: None,
            last_undo_block: usize::MAX,
            last_undo_len: 0,
        }
    }
}

impl WordCraftState {
    /// A step back of its own, also right after typing: for what changes much at once.
    pub fn push_undo_step(&mut self, blocks: &[DocBlock]) {
        self.last_undo_at = None;
        self.push_block_undo(blocks);
        self.last_undo_at = None;
    }

    /// Push a block-level undo snapshot with 500 ms same-block typing coalescing.
    pub fn push_block_undo(&mut self, blocks: &[DocBlock]) {
        let now = std::time::Instant::now();
        let same_typing_burst = self.last_undo_at.is_some_and(|t| {
            now.duration_since(t) < std::time::Duration::from_millis(500)
                && self.last_undo_block == self.active_block_idx
                && self.last_undo_len == blocks.len()
        });
        self.last_undo_at = Some(now);
        self.last_undo_block = self.active_block_idx;
        self.last_undo_len = blocks.len();
        self.block_redo.clear();
        if same_typing_burst && !self.block_undo.is_empty() {
            return;
        }
        self.block_undo
            .push_back((blocks.to_vec(), self.active_block_idx));
        while self.block_undo.len() > 100 {
            self.block_undo.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(id: u32, text: &str) -> DocBlock {
        DocBlock::Paragraph {
            id,
            text: text.into(),
            runs: Vec::new(),
            props: ParaProps::default(),
        }
    }

    #[test]
    fn themes_recolour_styles_but_not_hand_picked_colours() {
        use crate::engine::richtext::rgb_u32;
        use crate::engine::styles::ParaStyle;
        let h1 = ParaStyle::Heading(1).signature().color;
        let custom = rgb_u32([1, 200, 3]);
        for theme in DocTheme::ALL {
            assert_eq!(theme.tint(custom), custom);
            assert_eq!(theme.tint(0), 0);
            if theme == DocTheme::Office {
                assert_eq!(theme.tint(h1), h1);
            } else {
                assert_eq!(theme.tint(h1), rgb_u32(theme.colors().0));
            }
        }
    }

    #[test]
    fn text_fixes_keep_tables_and_formatting() {
        let bold = CharStyle {
            flags: BOLD,
            ..Default::default()
        };
        let mut wd = WordDocumentData::default();
        wd.blocks.push(DocBlock::Table(DocTable::new(1, 2, 2)));
        wd.blocks.push(para(2, "caf\u{e9} teh END"));
        if let DocBlock::Paragraph { runs, props, .. } = &mut wd.blocks[1] {
            let mut a = vec![CharStyle::default(); 12];
            a[9..].fill(bold);
            *runs = encode_runs(&a);
            props.shade = 0x00FF_0000;
        }
        let flow = wd.flatten_blocks_to_flow();
        let at = flow.find("teh").unwrap();
        let fix = (at..at + 3, "teh", "the big");
        assert_eq!(wd.apply_text_fixes(&flow, std::slice::from_ref(&fix)), 1);
        assert!(matches!(wd.blocks[0], DocBlock::Table(_)));
        let DocBlock::Paragraph {
            text, runs, props, ..
        } = &wd.blocks[1]
        else {
            panic!("paragraph was lost");
        };
        assert_eq!(text, "caf\u{e9} the big END");
        assert_eq!(props.shade, 0x00FF_0000);
        let a = decode_runs(runs, char_len(text));
        assert!(!a[12].has(BOLD) && a[13].has(BOLD) && a[15].has(BOLD));
        // A stale fix no longer matches the text and is ignored.
        let flow = wd.flatten_blocks_to_flow();
        assert_eq!(wd.apply_text_fixes(&flow, &[fix]), 0);
    }

    #[test]
    fn styled_headings_count_as_headings() {
        let text = format!("Intro{}", "\nBody text here.".repeat(14));
        let mut attrs = vec![CharStyle::default(); char_len(&text)];
        let missing = |a: &[CharStyle]| {
            check_accessibility_with_runs(&text, a, [255; 3], "T")
                .iter()
                .any(|i| i.rule == "No Headings Found")
        };
        assert!(missing(&attrs));
        attrs[..5].fill(crate::engine::styles::ParaStyle::Heading(1).signature());
        assert!(!missing(&attrs));
    }

    #[test]
    fn listings_refresh_in_place() {
        let mut wd = WordDocumentData::default();
        wd.blocks.push(para(1, "Body"));
        let first = wd.upsert_listing(0, "Index\nalpha  1");
        let again = wd.upsert_listing(0, "Index\nbeta  2");
        assert_eq!((first, again, wd.blocks.len()), (1, 1, 2));
        assert!(WordDocumentData::is_listing("Index\nbeta  2"));
        assert!(!WordDocumentData::is_listing("Index"));
    }

    #[test]
    fn unified_blocks_preserve_rich_runs_and_auto_paginate_with_footnotes() {
        let mut wd = WordDocumentData::default();
        let text = "# Chapter 1\nBody with note[^1]\n[^1]: Footnote detail";
        let mut attrs = vec![CharStyle::default(); char_len(text)];
        attrs[0].flags = BOLD;
        let runs = encode_runs(&attrs);
        wd.ensure_blocks_with_attrs(text, &runs);
        assert_eq!(wd.blocks.len(), 3);
        let (flat_t, flat_a) = wd.flatten_blocks_with_attrs();
        assert_eq!(flat_t, text);
        assert!(flat_a[0].has(BOLD));

        let pages = paginate_blocks(
            &wd.blocks,
            600.0,
            500.0,
            &FlowMeta::default(),
            &PageSetup::default(),
            1.0,
        );
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].footnotes.len(), 1);
        assert_eq!(pages[0].footnotes[0].0, "1");
    }

    #[test]
    fn omml_table_vmerge_odt_and_pdf_with_charts_work() {
        let omml = latex_to_omml(r"\frac{\alpha^2 + 1}{\sqrt{\beta_0}}");
        assert!(
            omml.contains("<m:f>")
                && omml.contains("<m:rad>")
                && omml.contains("<m:sSup>")
                && omml.contains("<m:sSub>")
        );

        let mut t = DocTable::new(1, 3, 3);
        assert!(t.merge_area((0, 0), (0, 1)));
        assert!(t.merge_area((1, 0), (2, 0)));
        assert_eq!(t.row_span_at(1, 0), 2);
        assert_eq!(t.row_span_at(2, 0), 0);
        assert!(t.split_cell(1, 0));

        let mut wd = WordDocumentData::default();
        wd.ensure_blocks("# Report\nHello world");
        let cid = wd.alloc_id();
        wd.blocks.push(DocBlock::Chart(DocChart::sample(cid)));
        let odt = export_odt("Report", "", &wd).unwrap();
        assert!(odt.starts_with(b"PK"));
        let (odt_txt, odt_wd) = import_odt(&odt).unwrap();
        assert!(odt_txt.contains("Hello world") && !odt_wd.blocks.is_empty());
        let pdf = export_text_document_pdf(
            "Report",
            "",
            &FlowMeta::default(),
            &PageSetup::default(),
            &wd,
            &NotebookAssets::default(),
        );
        assert!(pdf.starts_with(b"%PDF-1.") && pdf.ends_with(b"%%EOF"));

        // Verify mid-table splitting + cross-paragraph char selection + pixel-exact tab fill!
        let mut big_tbl = DocTable::new(9, 25, 2);
        let pages = paginate_blocks(
            &[DocBlock::Table(big_tbl.clone())],
            360.0,
            480.0,
            &FlowMeta::default(),
            &PageSetup::default(),
            1.0,
        );
        assert!(pages.len() >= 2 && pages[0].column_slices[0][0].row_range.is_some());
        big_tbl.rows[1][0] = "42".into();

        let mut blks = vec![
            DocBlock::Paragraph {
                id: 1,
                text: "Hello alpha beta".into(),
                runs: Vec::new(),
                props: Default::default(),
            },
            DocBlock::Paragraph {
                id: 2,
                text: "gamma delta world".into(),
                runs: Vec::new(),
                props: Default::default(),
            },
        ];
        let cs = CrossBlockSelection {
            anchor_block: 0,
            anchor_char: 6,
            focus_block: 1,
            focus_char: 11,
        };
        assert_eq!(cs.extract_text(&blks), "alpha beta\ngamma delta");
        let (nb, nc) = cs.delete_and_merge(&mut blks);
        assert_eq!((nb, nc), (0, 6));
        assert_eq!(blks.len(), 1);
        if let DocBlock::Paragraph { text, .. } = &blks[0] {
            assert_eq!(text, "Hello  world");
        }
    }

    #[test]
    fn refresh_generated_blocks_updates_toc_captions_tof_and_bibliography() {
        let mut wd = WordDocumentData {
            blocks: vec![
                DocBlock::Paragraph {
                    id: 1,
                    text: "Table of Contents\nold".into(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                },
                DocBlock::Paragraph {
                    id: 2,
                    text: "Intro".into(),
                    runs: Vec::new(),
                    props: ParaProps {
                        heading_level: 1,
                        ..Default::default()
                    },
                },
                DocBlock::Paragraph {
                    id: 3,
                    text: "Figure 9: First chart".into(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                },
                DocBlock::PageBreak { id: 4 },
                DocBlock::Paragraph {
                    id: 5,
                    text: "Methods".into(),
                    runs: Vec::new(),
                    props: ParaProps {
                        heading_level: 2,
                        ..Default::default()
                    },
                },
                DocBlock::Paragraph {
                    id: 6,
                    text: "Figure 42: Second chart".into(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                },
                DocBlock::Paragraph {
                    id: 7,
                    text: "Table of Figures\nold".into(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                },
                DocBlock::Paragraph {
                    id: 8,
                    text: "References\nold".into(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                },
            ],
            sources: vec![CitationSource {
                id: 9,
                author: "Ada Lovelace".into(),
                title: "Analytical Notes".into(),
                year: "1843".into(),
                publisher: "Taylor".into(),
                url: String::new(),
            }],
            ..Default::default()
        };
        let setup = PageSetup {
            page_num_format: 1,
            ..Default::default()
        };
        assert!(wd.refresh_generated_blocks(&FlowMeta::default(), &setup));
        let toc = match &wd.blocks[0] {
            DocBlock::Paragraph { text, .. } => text.as_str(),
            _ => "",
        };
        assert!(toc.contains("Intro") && toc.contains("i"));
        assert!(toc.contains("  Methods") && toc.contains("ii"));
        assert!(
            matches!(&wd.blocks[2], DocBlock::Paragraph { text, .. } if text == "Figure 1: First chart")
        );
        assert!(
            matches!(&wd.blocks[5], DocBlock::Paragraph { text, .. } if text == "Figure 2: Second chart")
        );
        let tof = match &wd.blocks[6] {
            DocBlock::Paragraph { text, .. } => text.as_str(),
            _ => "",
        };
        assert!(tof.contains("Figure 1: First chart") && tof.contains("Figure 2: Second chart"));
        assert!(tof.contains("ii"));
        let refs = match &wd.blocks[7] {
            DocBlock::Paragraph { text, .. } => text.as_str(),
            _ => "",
        };
        assert!(refs.contains("Ada Lovelace") && refs.contains("Analytical Notes"));
        let crefs = collect_cross_ref_targets_with_pages(&wd.blocks, &FlowMeta::default(), &setup);
        assert!(
            crefs
                .iter()
                .any(|(lbl, ins)| lbl.contains("Methods (p. ii)") && ins.contains("p. ii"))
        );
    }

    #[test]
    fn update_own_style_updates_matching_paragraphs_and_old_json_loads() {
        let old: ParaProps = serde_json::from_str(r#"{"indent_left_mm": 10.0}"#).unwrap();
        assert_eq!(old.style_id, None);
        assert!((old.indent_left_mm - 10.0).abs() < 0.01);

        let mut wd = WordDocumentData {
            blocks: vec![
                DocBlock::Paragraph {
                    id: 1,
                    text: "Styled body".into(),
                    runs: Vec::new(),
                    props: ParaProps {
                        style_id: Some("Lead".into()),
                        ..Default::default()
                    },
                },
                DocBlock::Paragraph {
                    id: 2,
                    text: "Unstyled body".into(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                },
            ],
            ..Default::default()
        };
        let look = CharStyle {
            flags: crate::engine::richtext::BOLD,
            size_pt: 14,
            ..Default::default()
        };
        let props = ParaProps {
            space_after_pt: Some(12.0),
            ..Default::default()
        };
        assert_eq!(wd.update_own_style_and_apply("Lead", look, props), 1);
        assert_eq!(wd.own_styles.len(), 1);
        if let DocBlock::Paragraph {
            props: pp, runs, ..
        } = &wd.blocks[0]
        {
            assert_eq!(pp.space_after_pt, Some(12.0));
            assert_eq!(pp.style_id.as_deref(), Some("Lead"));
            assert!(!runs.is_empty());
        } else {
            panic!("expected paragraph");
        }
        if let DocBlock::Paragraph { props: pp, .. } = &wd.blocks[1] {
            assert_eq!(pp.space_after_pt, None);
        }
    }
}
