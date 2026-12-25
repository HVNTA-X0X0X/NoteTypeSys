use fusion_ocr_core::{OcrError, Result};

use crate::ir::{DiagramPrimitive, Document, ElementContent, ElementKind};

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Export Unified Document IR to clean Markdown (headings, paragraphs, LaTeX, GFM tables).
pub fn export_markdown(doc: &Document) -> String {
    doc.to_markdown()
}

/// Export Unified Document IR to pretty-printed JSON.
pub fn export_json(doc: &Document) -> Result<String> {
    serde_json::to_string_pretty(doc)
        .map_err(|e| OcrError::InvalidOperation(format!("document JSON serialize failed: {e}")))
}

/// Export Unified Document IR to semantic HTML5 with native MathML (`<math>`),
/// HTML `<table>`, and inline `<svg>` for diagram primitives.
pub fn export_html_mathml(doc: &Document) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>NoteTypeSys FusionCore OCR</title></head><body>\n",
    );
    for page in &doc.pages {
        out.push_str(&format!(
            "<section class=\"ocr-page\" data-page=\"{}\" data-revision=\"{}\" style=\"width:{}px;height:{}px\">\n",
            page.id.0, page.revision, page.width, page.height
        ));
        let mut els: Vec<_> = page.elements.iter().collect();
        els.sort_by_key(|e| e.reading_order);
        for el in els {
            match &el.content {
                ElementContent::Text(t) => {
                    if el.kind == ElementKind::Heading {
                        out.push_str(&format!("  <h2>{}</h2>\n", escape_html(t)));
                    } else {
                        out.push_str(&format!("  <p>{}</p>\n", escape_html(t)));
                    }
                }
                ElementContent::Handwriting(t) => {
                    out.push_str(&format!(
                        "  <p class=\"handwriting\">{}</p>\n",
                        escape_html(t)
                    ));
                }
                ElementContent::Math(m) => {
                    out.push_str("  <div class=\"math\">");
                    out.push_str(&m.mathml);
                    out.push_str("</div>\n");
                }
                ElementContent::Table(tbl) => {
                    out.push_str("  <table>\n");
                    for r in 0..tbl.rows {
                        out.push_str("    <tr>");
                        for c in 0..tbl.cols {
                            let Some(cell) = tbl.cells.iter().find(|k| k.row == r && k.col == c)
                            else {
                                // Positions covered by a merged cell get no element of their own.
                                let covered = tbl.cells.iter().any(|k| {
                                    (k.row..k.row + k.row_span).contains(&r)
                                        && (k.col..k.col + k.col_span).contains(&c)
                                });
                                if !covered {
                                    out.push_str("<td></td>");
                                }
                                continue;
                            };
                            let mut attrs = String::new();
                            if cell.row_span > 1 {
                                attrs.push_str(&format!(" rowspan=\"{}\"", cell.row_span));
                            }
                            if cell.col_span > 1 {
                                attrs.push_str(&format!(" colspan=\"{}\"", cell.col_span));
                            }
                            let text = escape_html(&cell.text).replace('\n', "<br/>");
                            out.push_str(&format!("<td{attrs}>{text}</td>"));
                        }
                        out.push_str("</tr>\n");
                    }
                    out.push_str("  </table>\n");
                }
                ElementContent::Diagram(d) => {
                    out.push_str(&format!(
                        "  <svg class=\"diagram\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">\n",
                        el.bounds.width.max(1.0),
                        el.bounds.height.max(1.0),
                        el.bounds.x,
                        el.bounds.y,
                        el.bounds.width.max(1.0),
                        el.bounds.height.max(1.0)
                    ));
                    for prim in &d.primitives {
                        match prim {
                            DiagramPrimitive::Line { start, end }
                            | DiagramPrimitive::Arrow { start, end } => {
                                out.push_str(&format!(
                                    "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"currentColor\"/>\n",
                                    start.0, start.1, end.0, end.1
                                ));
                            }
                            DiagramPrimitive::Rectangle { bounds } => {
                                out.push_str(&format!(
                                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"currentColor\"/>\n",
                                    bounds.x, bounds.y, bounds.width, bounds.height
                                ));
                            }
                            DiagramPrimitive::Circle { center, radius } => {
                                out.push_str(&format!(
                                    "    <circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"currentColor\"/>\n",
                                    center.0, center.1, radius
                                ));
                            }
                            _ => {}
                        }
                    }
                    out.push_str("  </svg>\n");
                }
                ElementContent::ImageRef(r) => {
                    out.push_str(&format!("  <img src=\"{}\" alt=\"\"/>\n", escape_html(r)));
                }
            }
        }
        out.push_str("</section>\n");
    }
    out.push_str("</body></html>\n");
    out
}

/// Export Unified Document IR to standard hOCR XHTML (`ocr_page`, `ocr_line`, `bbox`, `x_wconf`).
pub fn export_hocr(doc: &Document) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"/><meta name=\"ocr-system\" content=\"fusion-ocr\"/></head><body>\n",
    );
    for page in &doc.pages {
        out.push_str(&format!(
            "<div class=\"ocr_page\" id=\"page_{}\" title=\"bbox 0 0 {} {}\">\n",
            page.id.0, page.width, page.height
        ));
        let mut els: Vec<_> = page.elements.iter().collect();
        els.sort_by_key(|e| e.reading_order);
        for el in els {
            let x0 = el.bounds.x.round() as i32;
            let y0 = el.bounds.y.round() as i32;
            let x1 = el.bounds.right().round() as i32;
            let y1 = el.bounds.bottom().round() as i32;
            let conf = (el.confidence.unwrap_or(0.0) * 100.0).round() as i32;
            let text = match &el.content {
                ElementContent::Text(t) | ElementContent::Handwriting(t) => t.as_str(),
                ElementContent::Math(m) => m.latex.as_str(),
                _ => "",
            };
            if !text.is_empty() {
                out.push_str(&format!(
                    "  <span class=\"ocr_line\" id=\"el_{}\" title=\"bbox {} {} {} {}; x_wconf {}\">{}</span>\n",
                    el.id.0,
                    x0,
                    y0,
                    x1,
                    y1,
                    conf,
                    escape_html(text)
                ));
            }
        }
        out.push_str("</div>\n");
    }
    out.push_str("</body></html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{DocumentElement, DocumentId, ElementId, Page, PageId, SourceReference};
    use crate::math_ir::build_math_expression;
    use fusion_ocr_core::{Quad, Rect};

    #[test]
    fn exports_html_mathml_hocr_and_json_roundtrip() {
        let mut doc = Document::new(DocumentId(1));
        let mut page = Page::new(PageId(1), 400, 300);
        let b1 = Rect::new(10.0, 10.0, 120.0, 20.0);
        page.elements.push(DocumentElement {
            id: ElementId(1),
            kind: ElementKind::Heading,
            quad: Quad::from_rect(b1),
            bounds: b1,
            content: ElementContent::Text("Calculus".into()),
            confidence: Some(0.97),
            source: SourceReference::ImageCrop {
                page_id: PageId(1),
                rect: b1,
                content_hash: 1,
            },
            reading_order: 0,
            version: 1,
            generation_id: 1,
            user_edited: false,
            doubtful: false,
        });
        let b2 = Rect::new(10.0, 40.0, 120.0, 44.0);
        page.elements.push(DocumentElement {
            id: ElementId(2),
            kind: ElementKind::Math,
            quad: Quad::from_rect(b2),
            bounds: b2,
            content: ElementContent::Math(build_math_expression(r"\frac{x}{y}")),
            confidence: Some(0.92),
            source: SourceReference::ImageCrop {
                page_id: PageId(1),
                rect: b2,
                content_hash: 2,
            },
            reading_order: 1,
            version: 1,
            generation_id: 1,
            user_edited: false,
            doubtful: false,
        });
        doc.pages.push(page);

        let html = export_html_mathml(&doc);
        assert!(html.contains("<h2>Calculus</h2>"));
        assert!(html.contains("<mfrac>"));

        let hocr = export_hocr(&doc);
        assert!(hocr.contains("bbox 10 10 130 30; x_wconf 97"));

        let json = export_json(&doc).unwrap();
        let parsed: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.pages.len(), 1);
    }

    #[test]
    fn merged_cells_become_spans() {
        use crate::ir::{TableCell, TableStructure};
        let r = fusion_ocr_core::Rect::new(0.0, 0.0, 10.0, 10.0);
        let cell = |row, col, row_span, col_span, text: &str| TableCell {
            row,
            col,
            row_span,
            col_span,
            bounds: r,
            text: text.into(),
            confidence: 1.0,
        };
        let table = TableStructure {
            rows: 2,
            cols: 2,
            bordered: true,
            cells: vec![
                cell(0, 0, 1, 2, "Total\n<all>"),
                cell(1, 0, 1, 1, "a"),
                cell(1, 1, 1, 1, "b"),
            ],
        };
        let mut page = Page::new(PageId(1), 10, 10);
        page.elements.push(DocumentElement {
            id: ElementId(1),
            kind: ElementKind::Table,
            quad: fusion_ocr_core::Quad::from_rect(r),
            bounds: r,
            content: ElementContent::Table(table),
            confidence: None,
            source: SourceReference::ImageCrop {
                page_id: PageId(1),
                rect: r,
                content_hash: 0,
            },
            reading_order: 0,
            version: 1,
            generation_id: 1,
            user_edited: false,
            doubtful: false,
        });
        let mut doc = Document::new(DocumentId(1));
        doc.pages.push(page);
        let html = export_html_mathml(&doc);
        assert!(
            html.contains("<td colspan=\"2\">Total<br/>&lt;all&gt;</td></tr>"),
            "{html}"
        );
    }
}
