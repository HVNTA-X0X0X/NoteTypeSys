//! Word (.docx) and Markdown for text documents.
//!
//! `to_docx` writes a real OOXML package: `[Content_Types].xml`, `_rels/.rels`, `word/document.xml`,
//! `word/styles.xml` and `word/_rels/document.xml.rels`. Paragraph styles are written as Word
//! styles (Title, Subtitle, Heading 1-6, Quote, Callout, Code), so documents get Word's navigation
//! pane and table of contents. `from_docx` reads the same back, including formatting from files
//! Word wrote itself.

#[path = "docx/body.rs"]
mod body;
#[path = "docx/look.rs"]
mod look;
#[path = "docx/math.rs"]
mod math;
#[path = "docx/read.rs"]
mod read;
#[path = "docx/runs.rs"]
mod runs;
#[path = "docx/write.rs"]
mod write;

pub(crate) use read::*;
use read::{MAX_CELLS, StyleNames, names_of, read_float};
pub(crate) use write::*;

use std::io::{Cursor, Read, Write};

#[cfg(test)]
use roxmltree::Document;
use roxmltree::Node;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::model::import_safety::{FAR_LARGER, parse_xml};

use super::pagesetup::PageSetup;
use super::richtext::{
    BOLD, CAPS, CharStyle, DOUBLE_STRIKE, FlowMeta, HIDDEN, ITALIC, LINES, SMALL_CAPS, STRIKE, SUB,
    SUPER, UNDERLINE, font_id, font_name, rgb_u32, u32_rgb,
};
use super::styles::{ParaStyle, footnote_defs, is_separator_row, paragraphs, parse_table_row};

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // XML 1.0 forbids most control characters.
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => o.push(c),
        }
    }
    o
}

fn hex(v: u32) -> String {
    let c = u32_rgb(v);
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn parse_hex(s: &str) -> Option<u32> {
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(rgb_u32([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
}

/// The document as Markdown. Headings, emphasis, strikethrough, lists, quotes and code blocks map
/// to their Markdown forms; underline, super and subscript use inline HTML.
pub fn to_markdown(text: &str, attrs: &[CharStyle]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut in_code = false;
    let paras = paragraphs(text, attrs);
    // With a Title as the single `#`, headings move down one level so the outline stays correct.
    let shift = paras.iter().any(|p| p.style == ParaStyle::Title) as usize;
    for p in paras {
        let base = p.style.signature();
        let is_code = p.style == ParaStyle::Code;
        if is_code && !in_code {
            out.push_str("```\n");
            in_code = true;
        } else if !is_code && in_code {
            out.push_str("```\n");
            in_code = false;
        }
        let raw: String = chars[p.start..p.end.min(chars.len())].iter().collect();
        if is_code {
            out.push_str(&raw);
            out.push('\n');
            continue;
        }
        if p.style == ParaStyle::Table {
            if !out.is_empty()
                && !out.ends_with("\n\n")
                && !out
                    .trim_end_matches('\n')
                    .lines()
                    .last()
                    .is_some_and(|l| l.trim_start().starts_with('|'))
            {
                out.push('\n');
            }
            out.push_str(raw.trim_end());
            out.push('\n');
            continue;
        }
        // Inline runs, with the style's own weight and slant left implicit.
        let mut line = String::new();
        let mut i = p.start;
        while i < p.end.min(chars.len()) {
            let st = attrs.get(i).copied().unwrap_or_default();
            let mut j = i;
            while j < p.end.min(chars.len()) && attrs.get(j).copied().unwrap_or_default() == st {
                j += 1;
            }
            let seg: String = chars[i..j].iter().collect();
            let mut t = md_escape(&seg);
            if st.has(BOLD) && !base.has(BOLD) {
                t = md_wrap(&t, "**", "**");
            }
            if st.has(ITALIC) && !base.has(ITALIC) {
                t = md_wrap(&t, "*", "*");
            }
            if st.has(STRIKE) {
                t = md_wrap(&t, "~~", "~~");
            }
            if st.has(UNDERLINE) {
                t = md_wrap(&t, "<u>", "</u>");
            }
            if st.has(SUPER) {
                t = md_wrap(&t, "<sup>", "</sup>");
            } else if st.has(SUB) {
                t = md_wrap(&t, "<sub>", "</sub>");
            }
            line.push_str(&t);
            i = j;
        }
        let prefix = match p.style {
            ParaStyle::Title => "# ".to_owned(),
            ParaStyle::Heading(n) => format!("{} ", "#".repeat((n as usize + shift).min(6))),
            ParaStyle::Quote | ParaStyle::Callout => "> ".to_owned(),
            _ => String::new(),
        };
        // Lists keep their marker, converted to Markdown's.
        let line = if prefix.is_empty() {
            if let Some(rest) = line.strip_prefix("\u{2022} ") {
                format!("- {rest}")
            } else if let Some(rest) = line.strip_prefix("[ ] ") {
                format!("- [ ] {rest}")
            } else if let Some(rest) = line.strip_prefix("[x] ") {
                format!("- [x] {rest}")
            } else {
                line
            }
        } else {
            line
        };
        let italic_only = p.style == ParaStyle::Subtitle && !line.is_empty();
        if italic_only {
            out.push_str(&md_wrap(&line, "*", "*"));
        } else {
            out.push_str(&prefix);
            out.push_str(&line);
        }
        out.push('\n');
    }
    if in_code {
        out.push_str("```\n");
    }
    out
}

#[cfg(test)]
/// Write the document as a `.docx` package with the default page setup.
pub fn to_docx(
    title: &str,
    text: &str,
    attrs: &[CharStyle],
    meta: &FlowMeta,
) -> Result<Vec<u8>, String> {
    to_docx_with(title, text, attrs, meta, &PageSetup::default())
}

#[cfg(test)]
/// Write the document as a `.docx` package.
pub fn to_docx_with(
    title: &str,
    text: &str,
    attrs: &[CharStyle],
    meta: &FlowMeta,
    setup: &PageSetup,
) -> Result<Vec<u8>, String> {
    to_docx_full(
        title,
        text,
        attrs,
        meta,
        setup,
        &crate::engine::wordcraft::WordDocumentData::default(),
        &crate::model::archive::NotebookAssets::default(),
    )
}

#[cfg(test)]
#[path = "docx/tests.rs"]
mod tests;
