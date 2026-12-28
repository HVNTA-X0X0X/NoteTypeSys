//! Tables in OpenDocument text with their looks: lines, fills, alignment and merged cells.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use super::super::*;
use crate::engine::richtext::{BOLD, ITALIC, u32_rgb};

/// The styles the tables of a document need, each written once.
#[derive(Default)]
pub struct Styles {
    named: HashMap<(&'static str, String), String>,
    pub xml: String,
}

impl Styles {
    fn name(&mut self, family: &'static str, inner: String) -> String {
        let next = format!("N{}", self.named.len() + 1);
        let name = self.named.entry((family, inner.clone())).or_insert(next);
        let name = name.clone();
        if !self.xml.contains(&format!("style:name=\"{name}\"")) {
            let _ = write!(
                self.xml,
                "<style:style style:name=\"{name}\" style:family=\"{family}\">{inner}</style:style>"
            );
        }
        name
    }
}

fn hex(color: u32) -> String {
    let [r, g, b] = u32_rgb(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn write(tbl: &DocTable, styles: &mut Styles, body: &mut String) {
    let cols = tbl.col_count().max(1);
    let rows = tbl.rows.len();
    let (around, across, along) = match tbl.style {
        DocTableStyle::Plain => (false, false, false),
        DocTableStyle::Lines => (false, true, false),
        DocTableStyle::Grid => (true, true, true),
        _ => (false, true, true),
    };
    // The name of the style keeps it for the way back.
    let _ = write!(
        body,
        "<table:table table:style-name=\"NTS_{}\">",
        tbl.style.label()
    );
    let sum: f32 = tbl.col_weights.iter().sum();
    for c in 0..cols {
        let share = match tbl.col_weights.get(c) {
            Some(w) if sum > 0.0 => w / sum,
            _ => 1.0 / cols as f32,
        };
        let wide = format!(
            "<style:table-column-properties style:column-width=\"{:.3}cm\"/>",
            share * 16.0
        );
        let name = styles.name("table-column", wide);
        let _ = write!(body, "<table:table-column table:style-name=\"{name}\"/>");
    }
    for (r, row) in tbl.rows.iter().enumerate() {
        let head = r == 0 && tbl.header_row;
        if head {
            body.push_str("<table:table-header-rows>");
        }
        body.push_str("<table:table-row>");
        for c in 0..row.len() {
            let (wide, tall) = (tbl.span_at(r, c), tbl.row_span_at(r, c));
            if wide == 0 || tall == 0 {
                body.push_str("<table:covered-table-cell/>");
                continue;
            }
            let look = tbl.look(r, c);
            let bold_head = head && tbl.style == DocTableStyle::Bold;
            let fill = if look.fill != 0 {
                Some(hex(look.fill))
            } else if bold_head {
                Some("#2f6feb".to_owned())
            } else if head && tbl.style != DocTableStyle::Plain {
                Some("#f2f4f8".to_owned())
            } else {
                None
            };
            let mut cell = String::from("<style:table-cell-properties fo:padding=\"0.1cm\"");
            if let Some(fill) = fill {
                let _ = write!(cell, " fo:background-color=\"{fill}\"");
            }
            for (side, on) in [
                ("top", across || around && r == 0),
                ("bottom", across || around && r + 1 == rows),
                ("left", along && c > 0 || around && c == 0),
                ("right", around && c + 1 == cols),
            ] {
                let line = if on { "0.5pt solid #cccccc" } else { "none" };
                let _ = write!(cell, " fo:border-{side}=\"{line}\"");
            }
            let down = ["top", "middle", "bottom"][usize::from(look.valign).min(2)];
            let _ = write!(cell, " style:vertical-align=\"{down}\"/>");
            let cell = styles.name("table-cell", cell);

            let across_at = ["start", "center", "end"][usize::from(look.align).min(2)];
            let mut words = format!(
                "<style:paragraph-properties fo:text-align=\"{across_at}\"/><style:text-properties"
            );
            if head || look.style.has(BOLD) {
                words.push_str(" fo:font-weight=\"bold\"");
            }
            if look.style.has(ITALIC) {
                words.push_str(" fo:font-style=\"italic\"");
            }
            if look.style.color != 0 {
                let _ = write!(words, " fo:color=\"{}\"", hex(look.style.color));
            } else if bold_head && look.fill == 0 {
                words.push_str(" fo:color=\"#ffffff\"");
            }
            words.push_str("/>");
            let words = styles.name("paragraph", words);

            let _ = write!(
                body,
                "<table:table-cell table:style-name=\"{cell}\" office:value-type=\"string\""
            );
            if wide > 1 {
                let _ = write!(body, " table:number-columns-spanned=\"{wide}\"");
            }
            if tall > 1 {
                let _ = write!(body, " table:number-rows-spanned=\"{tall}\"");
            }
            body.push('>');
            for line in tbl.display_cell(r, c).split('\n') {
                let line = xml_esc_math(line);
                let _ = write!(body, "<text:p text:style-name=\"{words}\">{line}</text:p>");
            }
            body.push_str("</table:table-cell>");
        }
        body.push_str("</table:table-row>");
        if head {
            body.push_str("</table:table-header-rows>");
        }
    }
    body.push_str("</table:table>");
}

/// Every attribute of every style, by the name of the style.
pub type Read = BTreeMap<String, BTreeMap<String, String>>;

pub fn read_styles(doc: &roxmltree::Document<'_>) -> Read {
    let mut out = Read::new();
    for style in doc.descendants().filter(|n| n.tag_name().name() == "style") {
        let Some(name) = style.attributes().find(|a| a.name() == "name") else {
            continue;
        };
        let all = out.entry(name.value().to_owned()).or_default();
        for part in style.children().filter(|n| n.is_element()) {
            for a in part.attributes() {
                all.insert(a.name().to_owned(), a.value().to_owned());
            }
        }
    }
    out
}

fn attr<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}

fn color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6)?;
    Some(0xFF00_0000 | u32::from_str_radix(digits, 16).ok()?)
}

pub fn read(node: roxmltree::Node<'_, '_>, styles: &Read, id: u32) -> Option<DocTable> {
    let rows: Vec<_> = node
        .descendants()
        .filter(|n| n.tag_name().name() == "table-row")
        .take(2000)
        .collect();
    let cells = |row: roxmltree::Node<'_, '_>| {
        row.children()
            .filter(|n| n.is_element() && n.tag_name().name().ends_with("table-cell"))
            .count()
    };
    let cols = rows.iter().map(|r| cells(*r)).max()?.clamp(1, 63);
    if rows.is_empty() {
        return None;
    }
    let mut tbl = DocTable::new(id, rows.len(), cols);
    tbl.header_row = node
        .children()
        .any(|n| n.tag_name().name() == "table-header-rows");
    tbl.banded_rows = false;
    let mut looks = vec![vec![CellLook::default(); cols]; rows.len()];
    let mut lined = false;
    for (r, row) in rows.iter().enumerate() {
        let each = row
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().ends_with("table-cell"));
        for (c, cell) in each.take(cols).enumerate() {
            if cell.tag_name().name() == "covered-table-cell" {
                continue;
            }
            let paragraphs: Vec<_> = cell
                .children()
                .filter(|n| n.tag_name().name() == "p")
                .collect();
            let words: Vec<String> = paragraphs
                .iter()
                .map(|p| {
                    p.descendants()
                        .filter_map(|d| d.is_text().then(|| d.text())?)
                        .collect()
                })
                .collect();
            tbl.rows[r][c] = words.join("\n");
            let span = |name| attr(cell, name).and_then(|v| v.parse::<usize>().ok());
            let wide = span("number-columns-spanned")
                .unwrap_or(1)
                .clamp(1, cols - c);
            let tall = span("number-rows-spanned")
                .unwrap_or(1)
                .clamp(1, rows.len() - r);
            if wide > 1 || tall > 1 {
                for y in r..r + tall {
                    for x in c..c + wide {
                        tbl.col_spans[y][x] = if x == c { wide as u8 } else { 0 };
                        tbl.row_spans[y][x] = if y == r { tall.min(255) as u8 } else { 0 };
                    }
                }
            }
            let look = &mut looks[r][c];
            if let Some(s) = attr(cell, "style-name").and_then(|n| styles.get(n)) {
                let head = r == 0 && tbl.header_row;
                let fill = s.get("background-color").and_then(|v| color(v));
                // The colours a head has by itself are not a choice for the cell.
                let own = |f: u32| !(head && matches!(f & 0xFF_FFFF, 0xF2F4F8 | 0x2F6FEB));
                look.fill = fill.filter(|f| own(*f)).unwrap_or(0);
                look.valign = match s.get("vertical-align").map(String::as_str) {
                    Some("middle") => 1,
                    Some("bottom") => 2,
                    _ => 0,
                };
                lined |= s
                    .iter()
                    .any(|(k, v)| k.starts_with("border") && v != "none");
            }
            let first = paragraphs.first().and_then(|p| attr(*p, "style-name"));
            if let Some(s) = first.and_then(|n| styles.get(n)) {
                let head = r == 0 && tbl.header_row;
                look.align = match s.get("text-align").map(String::as_str) {
                    Some("center") => 1,
                    Some("end" | "right") => 2,
                    _ => 0,
                };
                if !head && s.get("font-weight").is_some_and(|v| v == "bold") {
                    look.style.flags |= BOLD;
                }
                if s.get("font-style").is_some_and(|v| v == "italic") {
                    look.style.flags |= ITALIC;
                }
                let ink = s.get("color").and_then(|v| color(v)).unwrap_or(0);
                look.style.color = if head && ink == 0xFFFF_FFFF { 0 } else { ink };
            }
        }
    }
    let kept = attr(node, "style-name").and_then(|n| n.strip_prefix("NTS_"));
    tbl.style = DocTableStyle::ALL
        .into_iter()
        .find(|s| Some(s.label()) == kept)
        .unwrap_or(if lined {
            DocTableStyle::Grid
        } else {
            DocTableStyle::Plain
        });
    if looks.iter().flatten().any(|l| *l != CellLook::default()) {
        tbl.looks = looks;
    }
    tbl.ensure_grid_invariants();
    Some(tbl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_keeps_its_looks_through_odt() {
        let mut tbl = DocTable::new(1, 3, 3);
        tbl.style = DocTableStyle::Lines;
        tbl.header_row = true;
        tbl.rows[1][0] = "one\ntwo".to_owned();
        tbl.restyle((1, 1), (1, 1), |l| {
            l.fill = 0xFF12_3456;
            l.align = 2;
            l.valign = 1;
            l.style.flags |= ITALIC;
        });
        tbl.col_spans[2][0] = 2;
        tbl.col_spans[2][1] = 0;
        let mut wd = WordDocumentData::default();
        wd.blocks.push(DocBlock::Table(tbl.clone()));
        let bytes = export_odt("t", "", &wd).unwrap();
        let (_, back) = super::super::import_odt(&bytes).unwrap();
        let DocBlock::Table(back) = &back.blocks[0] else {
            panic!("no table");
        };
        assert_eq!(back.style, DocTableStyle::Lines);
        assert!(back.header_row);
        assert_eq!(back.rows[1][0], "one\ntwo");
        assert_eq!(back.look(1, 1), tbl.look(1, 1));
        assert_eq!(back.span_at(2, 0), 2);
        assert_eq!(back.span_at(2, 1), 0);
    }
}
