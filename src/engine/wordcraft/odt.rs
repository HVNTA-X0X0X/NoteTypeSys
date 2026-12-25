//! OpenDocument text, both ways.

use super::*;

pub fn export_odt(
    title: &str,
    text: &str,
    word_data: &WordDocumentData,
) -> Result<Vec<u8>, String> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // ODF spec requires `mimetype` as the first uncompressed entry
    zip.start_file("mimetype", stored)
        .map_err(|e| e.to_string())?;
    zip.write_all(b"application/vnd.oasis.opendocument.text")
        .map_err(|e| e.to_string())?;

    let mut body = String::with_capacity(4096);
    if !word_data.blocks.is_empty() {
        for blk in &word_data.blocks {
            match blk {
                DocBlock::Paragraph {
                    text: pt, props, ..
                } => {
                    let hl = blk.heading_level();
                    if hl > 0 && hl <= 3 {
                        let clean = pt.trim_start_matches('#').trim_start();
                        let _ = write!(
                            body,
                            "<text:h text:outline-level=\"{hl}\">{}</text:h>",
                            xml_esc_math(clean)
                        );
                    } else {
                        let st = if props.quote_bar {
                            " text:style-name=\"Quotations\""
                        } else {
                            ""
                        };
                        let _ = write!(body, "<text:p{st}>{}</text:p>", xml_esc_math(pt));
                    }
                }
                DocBlock::Table(tbl) => {
                    let cols = tbl.col_count().max(1);
                    body.push_str("<table:table>");
                    let _ = write!(
                        body,
                        "<table:table-column table:number-columns-repeated=\"{cols}\"/>"
                    );
                    for (ri, row) in tbl.rows.iter().enumerate() {
                        body.push_str("<table:table-row>");
                        for ci in 0..row.len() {
                            if tbl.span_at(ri, ci) == 0 || tbl.row_span_at(ri, ci) == 0 {
                                continue;
                            }
                            let val = tbl.display_cell(ri, ci);
                            let _ = write!(
                                body,
                                "<table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>",
                                xml_esc_math(&val)
                            );
                        }
                        body.push_str("</table:table-row>");
                    }
                    body.push_str("</table:table>");
                }
                DocBlock::Equation { latex, .. } => {
                    let _ = write!(body, "<text:p>Equation: {}</text:p>", xml_esc_math(latex));
                }
                DocBlock::Image { caption, .. } => {
                    let _ = write!(body, "<text:p>[Image: {}]</text:p>", xml_esc_math(caption));
                }
                DocBlock::Chart(ch) => {
                    let _ = write!(
                        body,
                        "<text:p>[Chart: {}]</text:p>",
                        xml_esc_math(&ch.title)
                    );
                }
                DocBlock::SmartArt(sa) => {
                    let _ = write!(
                        body,
                        "<text:p>{}: {}</text:p>",
                        xml_esc_math(&sa.title),
                        xml_esc_math(&sa.nodes.join(" → "))
                    );
                }
                DocBlock::WordArt(wa) => {
                    let _ = write!(
                        body,
                        "<text:h text:outline-level=\"1\">{}</text:h>",
                        xml_esc_math(&wa.text)
                    );
                }
                DocBlock::FormControl(fc) => {
                    let _ = write!(
                        body,
                        "<text:p>[Field: {}]</text:p>",
                        xml_esc_math(&fc.label)
                    );
                }
                DocBlock::PageBreak { .. }
                | DocBlock::SectionBreak {
                    next_page: true, ..
                } => {
                    body.push_str("<text:p text:style-name=\"PageBreak\"/>");
                }
                DocBlock::SectionBreak {
                    next_page: false, ..
                } => {}
            }
        }
    } else {
        for line in text.lines() {
            let _ = write!(body, "<text:p>{}</text:p>", xml_esc_math(line));
        }
    }

    let content_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
         xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
         xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" office:version=\"1.2\">\
         <office:automatic-styles><style:style style:name=\"PageBreak\" style:family=\"paragraph\"><style:paragraph-properties fo:break-before=\"page\"/></style:style></office:automatic-styles>\
         <office:body><office:text>{body}</office:text></office:body></office:document-content>"
    );
    let meta_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" office:version=\"1.2\">\
         <office:meta><dc:title>{}</dc:title></office:meta></office:document-meta>",
        xml_esc_math(title)
    );
    let manifest_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.2\">\
        <manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>\
        <manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/>\
        <manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/>\
        </manifest:manifest>";

    for (name, xml) in [
        ("content.xml", content_xml.as_str()),
        ("meta.xml", meta_xml.as_str()),
        ("META-INF/manifest.xml", manifest_xml),
    ] {
        zip.start_file(name, deflated).map_err(|e| e.to_string())?;
        zip.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Pure-Rust OpenDocument Text (`.odt`) importer reading `<text:h>`, `<text:p>`, and `<table:table>`
/// directly into unified `WordDocumentData.blocks` + `flow_text`.
pub fn import_odt(bytes: &[u8]) -> Result<(String, WordDocumentData), String> {
    use std::io::Read as _;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("Invalid ODT archive: {e}"))?;
    let mut content_xml = String::new();
    zip.by_name("content.xml")
        .map_err(|_| "ODT archive missing content.xml".to_owned())?
        .take(32 * 1024 * 1024)
        .read_to_string(&mut content_xml)
        .map_err(|e| e.to_string())?;
    let doc =
        roxmltree::Document::parse(&content_xml).map_err(|e| format!("ODT XML error: {e}"))?;
    let mut wd = WordDocumentData::default();
    if let Some(body_text) = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "text")
    {
        for child in body_text.children().filter(|n| n.is_element()) {
            match child.tag_name().name() {
                "h" => {
                    let lvl = child
                        .attributes()
                        .find(|a| a.name() == "outline-level")
                        .and_then(|a| a.value().parse::<u8>().ok())
                        .unwrap_or(1)
                        .clamp(1, 3);
                    let txt: String = child
                        .descendants()
                        .filter(|d| d.is_text())
                        .filter_map(|d| d.text())
                        .collect();
                    let id = wd.alloc_id();
                    wd.blocks.push(DocBlock::Paragraph {
                        id,
                        text: txt,
                        runs: Vec::new(),
                        props: ParaProps {
                            heading_level: lvl,
                            ..Default::default()
                        },
                    });
                }
                "p" => {
                    let is_pb = child
                        .attributes()
                        .any(|a| a.name() == "style-name" && a.value() == "PageBreak");
                    let txt: String = child
                        .descendants()
                        .filter(|d| d.is_text())
                        .filter_map(|d| d.text())
                        .collect();
                    if is_pb && txt.trim().is_empty() {
                        let id = wd.alloc_id();
                        wd.blocks.push(DocBlock::PageBreak { id });
                    } else {
                        let id = wd.alloc_id();
                        wd.blocks.push(DocBlock::Paragraph {
                            id,
                            text: txt,
                            runs: Vec::new(),
                            props: ParaProps::default(),
                        });
                    }
                }
                "table" => {
                    let mut rows_out: Vec<Vec<String>> = Vec::new();
                    for tr in child
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().name() == "table-row")
                    {
                        let mut r = Vec::new();
                        for tc in tr
                            .children()
                            .filter(|n| n.is_element() && n.tag_name().name() == "table-cell")
                        {
                            let cell_txt: String = tc
                                .descendants()
                                .filter(|d| d.is_text())
                                .filter_map(|d| d.text())
                                .collect();
                            r.push(cell_txt);
                        }
                        if !r.is_empty() {
                            rows_out.push(r);
                        }
                    }
                    if !rows_out.is_empty() {
                        let cols = rows_out
                            .iter()
                            .map(Vec::len)
                            .max()
                            .unwrap_or(1)
                            .clamp(1, 12);
                        for r in &mut rows_out {
                            r.resize(cols, String::new());
                        }
                        let tid = wd.alloc_id();
                        let mut tbl = DocTable::new(tid, rows_out.len(), cols);
                        tbl.rows = rows_out;
                        tbl.ensure_grid_invariants();
                        wd.blocks.push(DocBlock::Table(tbl));
                    }
                }
                _ => {}
            }
        }
    }
    if wd.blocks.is_empty() {
        let id = wd.alloc_id();
        wd.blocks.push(DocBlock::Paragraph {
            id,
            text: String::new(),
            runs: Vec::new(),
            props: ParaProps::default(),
        });
    }
    let flat = wd.flatten_blocks_to_flow();
    Ok((flat, wd))
}

// ============================================================================
// 12b. Multi-Level Hierarchical Lists, Cross-References, Table of Authorities & Envelopes
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListScheme {
    #[default]
    Decimal,
    Hierarchical, // 1.1., 1.1.1.
    LowerAlpha,   // a., b., c.
    LowerRoman,   // i., ii., iii.
}

impl ListScheme {
    pub const ALL: [Self; 4] = [
        Self::Decimal,
        Self::Hierarchical,
        Self::LowerAlpha,
        Self::LowerRoman,
    ];
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Decimal => "1. 2. 3.",
            Self::Hierarchical => "1.1.1.",
            Self::LowerAlpha => "a. b. c.",
            Self::LowerRoman => "i. ii. iii.",
        }
    }
}

pub fn to_lower_roman(mut n: usize) -> String {
    let table = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for &(v, sym) in &table {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}
