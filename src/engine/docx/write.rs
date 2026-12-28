//! Text documents to Word.

use super::*;
use crate::engine::wordcraft::DocTableStyle;
use std::fmt::Write as _;

/// Run properties for formatting that differs from the paragraph style's own.
pub(super) fn rpr(c: &CharStyle, base: &CharStyle) -> String {
    use std::fmt::Write as _;
    let mut o = String::new();
    let ensure_open = |buf: &mut String| {
        if buf.is_empty() {
            buf.reserve(64);
            buf.push_str("<w:rPr>");
        }
    };
    if c.font != base.font && c.font != 0 {
        ensure_open(&mut o);
        let n = esc(font_name(c.font));
        let _ = write!(
            o,
            "<w:rFonts w:ascii=\"{n}\" w:hAnsi=\"{n}\" w:cs=\"{n}\"/>"
        );
    }
    if c.has(BOLD) && !base.has(BOLD) {
        ensure_open(&mut o);
        o.push_str("<w:b/>");
    }
    if c.has(ITALIC) && !base.has(ITALIC) {
        ensure_open(&mut o);
        o.push_str("<w:i/>");
    }
    if c.fx & CAPS != 0 {
        ensure_open(&mut o);
        o.push_str("<w:caps/>");
    }
    if c.has(SMALL_CAPS) {
        ensure_open(&mut o);
        o.push_str("<w:smallCaps/>");
    }
    if c.has(STRIKE) {
        ensure_open(&mut o);
        let twice = c.fx & DOUBLE_STRIKE != 0;
        o.push_str(if twice { "<w:dstrike/>" } else { "<w:strike/>" });
    }
    if c.fx & HIDDEN != 0 {
        ensure_open(&mut o);
        o.push_str("<w:vanish/>");
    }
    if c.color != base.color && c.color != 0 {
        ensure_open(&mut o);
        let _ = write!(o, "<w:color w:val=\"{}\"/>", hex(c.color));
    }
    if c.spacing != 0 {
        ensure_open(&mut o);
        let _ = write!(o, "<w:spacing w:val=\"{}\"/>", c.spacing as i32 * 2);
    }
    if c.size_pt != 0 && c.half_points(0) != base.half_points(0) {
        ensure_open(&mut o);
        let half_pt = c.half_points(0);
        let _ = write!(
            o,
            "<w:sz w:val=\"{half_pt}\"/><w:szCs w:val=\"{half_pt}\"/>"
        );
    }
    if c.bg != base.bg && c.bg != 0 {
        ensure_open(&mut o);
        let _ = write!(
            o,
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
            hex(c.bg)
        );
    }
    if let Some(kind) = c.line_below() {
        ensure_open(&mut o);
        let _ = write!(o, "<w:u w:val=\"{}\"/>", LINES[kind]);
    }
    if c.has(SUPER) {
        ensure_open(&mut o);
        o.push_str("<w:vertAlign w:val=\"superscript\"/>");
    } else if c.has(SUB) {
        ensure_open(&mut o);
        o.push_str("<w:vertAlign w:val=\"subscript\"/>");
    }
    if !o.is_empty() {
        o.push_str("</w:rPr>");
    }
    o
}

pub(super) fn styles_xml(meta: &FlowMeta, theme: crate::engine::wordcraft::DocTheme) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"{W_NS}\">"
    );
    let df = esc(font_name(meta.default_font));
    s += &format!(
        "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{df}\" w:hAnsi=\"{df}\" w:cs=\"{df}\"/><w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/></w:rPr></w:rPrDefault></w:docDefaults>",
        meta.default_size_pt as u32 * 2,
        meta.default_size_pt as u32 * 2
    );
    for st in ParaStyle::ALL {
        let sig = st.signature();
        let id = st.word_id();
        let mut r = String::new();
        if sig.font != 0 {
            let n = esc(font_name(sig.font));
            r += &format!("<w:rFonts w:ascii=\"{n}\" w:hAnsi=\"{n}\" w:cs=\"{n}\"/>");
        }
        if sig.has(BOLD) {
            r += "<w:b/>";
        }
        if sig.has(ITALIC) {
            r += "<w:i/>";
        }
        if sig.color != 0 {
            r += &format!("<w:color w:val=\"{}\"/>", hex(theme.tint(sig.color)));
        }
        if sig.size_pt != 0 {
            r += &format!(
                "<w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/>",
                sig.size_pt as u32 * 2,
                sig.size_pt as u32 * 2
            );
        }
        let mut p = String::new();
        if let ParaStyle::Heading(n) = st {
            p += &format!("<w:keepNext/><w:outlineLvl w:val=\"{}\"/>", n - 1);
        }
        if sig.bg != 0 {
            p += &format!(
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                hex(sig.bg)
            );
        }
        let (ptype, default) = if st == ParaStyle::Normal {
            (" w:default=\"1\"", "")
        } else {
            ("", "<w:basedOn w:val=\"Normal\"/>")
        };
        s += &format!(
            "<w:style w:type=\"paragraph\"{ptype} w:styleId=\"{id}\"><w:name w:val=\"{}\"/>{default}{}{}</w:style>",
            esc(&st.label()),
            if p.is_empty() {
                String::new()
            } else {
                format!("<w:pPr>{p}</w:pPr>")
            },
            if r.is_empty() {
                String::new()
            } else {
                format!("<w:rPr>{r}</w:rPr>")
            }
        );
    }
    s += "</w:styles>";
    s
}

pub(super) fn document_xml(
    text: &str,
    attrs: &[CharStyle],
    meta: &FlowMeta,
    setup: &PageSetup,
) -> String {
    let chars: Vec<char> = text.chars().collect();
    let jc = ["left", "center", "right", "both"][meta.align.min(3) as usize];
    let mut body = String::new();
    let paras = paragraphs(text, attrs);
    let mut pi = 0;
    let defs = footnote_defs(text);
    while pi < paras.len() {
        let p = paras[pi].clone();
        pi += 1;
        // Definitions become real footnotes (footnotes.xml), so they leave the body.
        if defs.iter().any(|d| d.paragraph == pi - 1) {
            continue;
        }
        if p.style == ParaStyle::Table {
            let mut lines = vec![
                chars[p.start..p.end.min(chars.len())]
                    .iter()
                    .collect::<String>(),
            ];
            while pi < paras.len() && paras[pi].style == ParaStyle::Table {
                lines.push(
                    chars[paras[pi].start..paras[pi].end.min(chars.len())]
                        .iter()
                        .collect(),
                );
                pi += 1;
            }
            body += &table_xml(&lines);
            continue;
        }
        let base = p.style.signature();
        let mut ppr = String::new();
        if p.style != ParaStyle::Normal {
            ppr += &format!("<w:pStyle w:val=\"{}\"/>", p.style.word_id());
        }
        ppr += &format!(
            "<w:spacing w:line=\"{}\" w:lineRule=\"auto\"/><w:jc w:val=\"{jc}\"/>",
            (meta.line_spacing * 240.0).round() as i32
        );
        body += &format!("<w:p><w:pPr>{ppr}</w:pPr>");
        // Group characters into runs of identical formatting.
        let mut i = p.start;
        while i < p.end.min(chars.len()) {
            let st = attrs.get(i).copied().unwrap_or_default();
            let mut j = i;
            while j < p.end.min(chars.len()) && attrs.get(j).copied().unwrap_or_default() == st {
                j += 1;
            }
            let mut run = String::new();
            let mut buf = String::new();
            let flush = |buf: &mut String, run: &mut String| {
                if !buf.is_empty() {
                    *run += &format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(buf));
                    buf.clear();
                }
            };
            let seg = &chars[i..j];
            let mut k = 0;
            let mut refs: Vec<(String, usize)> = Vec::new();
            while k < seg.len() {
                let c = seg[k];
                if c == '['
                    && seg.get(k + 1) == Some(&'^')
                    && let Some(close) = seg[k..].iter().position(|&x| x == ']')
                {
                    let id: String = seg[k + 2..k + close].iter().collect();
                    if let Some(n) = defs.iter().position(|d| d.id == id) {
                        flush(&mut buf, &mut run);
                        // Footnote ids 0 and 1 are reserved for separators.
                        refs.push((
                            format!("<w:footnoteReference w:id=\"{}\"/>", n + 2),
                            run.len(),
                        ));
                        run += "\u{0}";
                        k += close + 1;
                        continue;
                    }
                }
                if c == '\t' {
                    flush(&mut buf, &mut run);
                    run += "<w:tab/>";
                } else {
                    buf.push(c);
                }
                k += 1;
            }
            flush(&mut buf, &mut run);
            if refs.is_empty() {
                if !run.is_empty() {
                    body += &format!("<w:r>{}{run}</w:r>", rpr(&st, &base));
                }
            } else {
                // Split the run around each reference mark.
                for (n, part) in run.split('\u{0}').enumerate() {
                    if !part.is_empty() {
                        body += &format!("<w:r>{}{part}</w:r>", rpr(&st, &base));
                    }
                    if let Some((r, _)) = refs.get(n) {
                        body += &format!(
                            "<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>{r}</w:r>"
                        );
                    }
                }
            }
            i = j;
        }
        body += "</w:p>";
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"{W_NS}\" xmlns:r=\"{REL_NS}\"><w:body>{body}{}</w:body></w:document>",
        sect_pr(setup)
    )
}

/// A `<w:tbl>` for consecutive pipe-table lines. A separator line marks the row above as the header.
pub(super) fn table_xml(lines: &[String]) -> String {
    let mut rows: Vec<Vec<String>> = lines.iter().map(|l| parse_table_row(l)).collect();
    let header = rows.get(1).is_some_and(|r| is_separator_row(r));
    if header {
        rows.remove(1);
    } else {
        rows.retain(|r| !is_separator_row(r));
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let width = 9026 / cols;
    let b =
        |n: &str| format!("<w:{n} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"A0A8B8\"/>");
    let mut x = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>{}{}{}{}{}{}</w:tblBorders></w:tblPr><w:tblGrid>{}</w:tblGrid>",
        b("top"),
        b("left"),
        b("bottom"),
        b("right"),
        b("insideH"),
        b("insideV"),
        (0..cols)
            .map(|_| format!("<w:gridCol w:w=\"{width}\"/>"))
            .collect::<String>()
    );
    for (ri, row) in rows.iter().enumerate() {
        x += "<w:tr>";
        if ri == 0 && header {
            x += "<w:trPr><w:tblHeader/></w:trPr>";
        }
        for c in 0..cols {
            let cell = row.get(c).map(String::as_str).unwrap_or("");
            let shade = if ri == 0 && header {
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EEF1F6\"/>"
            } else {
                ""
            };
            let bold = if ri == 0 && header {
                "<w:rPr><w:b/></w:rPr>"
            } else {
                ""
            };
            x += &format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/>{shade}</w:tcPr><w:p><w:r>{bold}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>",
                esc(cell)
            );
        }
        x += "</w:tr>";
    }
    x + "</w:tbl>"
}

pub(super) fn footnotes_xml(defs: &[FootnoteDef]) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:footnotes xmlns:w=\"{W_NS}\" xmlns:r=\"{REL_NS}\">"
    );
    x += "<w:footnote w:type=\"separator\" w:id=\"0\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>";
    x += "<w:footnote w:type=\"continuationSeparator\" w:id=\"1\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>";
    for (n, d) in defs.iter().enumerate() {
        x += &format!(
            "<w:footnote w:id=\"{}\"><w:p><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> {}</w:t></w:r></w:p></w:footnote>",
            n + 2,
            esc(d.text.trim())
        );
    }
    x + "</w:footnotes>"
}

/// Section properties: paper, margins, columns and header/footer references.
pub(super) fn sect_pr(setup: &PageSetup) -> String {
    let (w, h) = setup.paper_mm();
    let m = setup.safe_margins_mm();
    let t = PageSetup::twips;
    let mut refs = String::new();
    if !setup.header.trim().is_empty() || !setup.watermark.trim().is_empty() {
        refs += "<w:headerReference w:type=\"default\" r:id=\"rId3\"/>";
    }
    if !setup.footer.trim().is_empty() {
        refs += "<w:footerReference w:type=\"default\" r:id=\"rId4\"/>";
    }
    if setup.different_first_page && !setup.first_header.trim().is_empty() {
        refs += "<w:headerReference w:type=\"first\" r:id=\"rId8\"/>";
    }
    if setup.different_first_page && !setup.first_footer.trim().is_empty() {
        refs += "<w:footerReference w:type=\"first\" r:id=\"rId9\"/>";
    }
    if setup.different_odd_even && !setup.even_header.trim().is_empty() {
        refs += "<w:headerReference w:type=\"even\" r:id=\"rId10\"/>";
    }
    if setup.different_odd_even && !setup.even_footer.trim().is_empty() {
        refs += "<w:footerReference w:type=\"even\" r:id=\"rId11\"/>";
    }
    let borders = match setup.page_border {
        1 => {
            "<w:pgBorders w:offsetFrom=\"page\"><w:top w:val=\"single\" w:sz=\"4\" w:space=\"24\" w:color=\"888888\"/><w:left w:val=\"single\" w:sz=\"4\" w:space=\"24\" w:color=\"888888\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"24\" w:color=\"888888\"/><w:right w:val=\"single\" w:sz=\"4\" w:space=\"24\" w:color=\"888888\"/></w:pgBorders>"
        }
        2 => {
            "<w:pgBorders w:offsetFrom=\"page\"><w:top w:val=\"single\" w:sz=\"12\" w:space=\"24\" w:color=\"444444\"/><w:left w:val=\"single\" w:sz=\"12\" w:space=\"24\" w:color=\"444444\"/><w:bottom w:val=\"single\" w:sz=\"12\" w:space=\"24\" w:color=\"444444\"/><w:right w:val=\"single\" w:sz=\"12\" w:space=\"24\" w:color=\"444444\"/></w:pgBorders>"
        }
        3 => {
            "<w:pgBorders w:offsetFrom=\"page\"><w:top w:val=\"double\" w:sz=\"6\" w:space=\"24\" w:color=\"555555\"/><w:left w:val=\"double\" w:sz=\"6\" w:space=\"24\" w:color=\"555555\"/><w:bottom w:val=\"double\" w:sz=\"6\" w:space=\"24\" w:color=\"555555\"/><w:right w:val=\"double\" w:sz=\"6\" w:space=\"24\" w:color=\"555555\"/></w:pgBorders>"
        }
        _ => "",
    };
    let ln_nums = if setup.line_numbers {
        "<w:lnNumType w:countBy=\"1\" w:restart=\"continuous\"/>"
    } else {
        ""
    };
    let title_pg = if setup.different_first_page {
        "<w:titlePg/>"
    } else {
        ""
    };
    let cols = if setup.columns() > 1 {
        format!("<w:cols w:num=\"{}\" w:space=\"708\"/>", setup.columns())
    } else {
        String::new()
    };
    format!(
        "<w:sectPr>{refs}<w:pgSz w:w=\"{}\" w:h=\"{}\"{}/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>{borders}{ln_nums}{cols}{title_pg}</w:sectPr>",
        t(w),
        t(h),
        if setup.landscape {
            " w:orient=\"landscape\""
        } else {
            ""
        },
        t(m[0]),
        t(m[1]),
        t(m[2]),
        t(m[3])
    )
}

/// A header or footer part. `{page}` and `{pages}` become Word fields so they count in Word.
pub(super) fn header_footer_xml(kind: &str, template: &str, title: &str, date: &str) -> String {
    let tmpl = template.replace("{title}", title).replace("{date}", date);
    let mut runs = String::new();
    let mut rest = tmpl.as_str();
    while !rest.is_empty() {
        let next = ["{pages}", "{page}"]
            .iter()
            .filter_map(|t| rest.find(t).map(|i| (i, *t)))
            .min_by_key(|(i, _)| *i);
        match next {
            Some((i, tok)) => {
                if i > 0 {
                    runs += &format!(
                        "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                        esc(&rest[..i])
                    );
                }
                let instr = if tok == "{pages}" { "NUMPAGES" } else { "PAGE" };
                runs += &format!(
                    "<w:fldSimple w:instr=\" {instr} \"><w:r><w:t>1</w:t></w:r></w:fldSimple>"
                );
                rest = &rest[i + tok.len()..];
            }
            None => {
                runs += &format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", esc(rest));
                break;
            }
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{kind} xmlns:w=\"{W_NS}\" xmlns:r=\"{REL_NS}\"><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>{runs}</w:p></w:{kind}>"
    )
}

pub(super) const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
pub(super) const WP_NS: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
pub(super) const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
pub(super) const PIC_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
pub(super) const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

pub(super) fn numbering_xml() -> &'static str {
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
     <w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
     <w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"•\"/></w:lvl><w:lvl w:ilvl=\"1\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"◦\"/></w:lvl></w:abstractNum>\
     <w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/></w:lvl><w:lvl w:ilvl=\"1\"><w:start w:val=\"1\"/><w:numFmt w:val=\"lowerLetter\"/><w:lvlText w:val=\"%2.\"/></w:lvl></w:abstractNum>\
     <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>\
     <w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num>\
     </w:numbering>"
}

pub(super) fn chart_space_xml(ch: &crate::engine::wordcraft::DocChart) -> String {
    use crate::engine::wordcraft::ChartKind;
    let plot_tag = match ch.kind {
        ChartKind::Bar => "c:barChart",
        ChartKind::Line => "c:lineChart",
        ChartKind::Pie => "c:pieChart",
    };
    let bar_dir = if ch.kind == ChartKind::Bar {
        "<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>"
    } else {
        ""
    };
    let mut cats = String::new();
    let mut vals = String::new();
    let n = ch.categories.len().min(ch.values.len());
    for i in 0..n {
        cats += &format!(
            "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>",
            esc(&ch.categories[i])
        );
        vals += &format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", ch.values[i]);
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <c:chartSpace xmlns:c=\"{C_NS}\" xmlns:a=\"{A_NS}\" xmlns:r=\"{REL_NS}\">\
         <c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx></c:title>\
         <c:plotArea><{plot_tag}>{bar_dir}<c:ser><c:idx val=\"0\"/><c:order val=\"0\"/>\
         <c:cat><c:strLit><c:ptCount val=\"{n}\"/>{cats}</c:strLit></c:cat>\
         <c:val><c:numLit><c:ptCount val=\"{n}\"/>{vals}</c:numLit></c:val>\
         </c:ser></{plot_tag}></c:plotArea></c:chart></c:chartSpace>",
        esc(&ch.title)
    )
}

/// The rest of `docProps/core.xml`.
fn about_xml(about: &crate::engine::wordcraft::About) -> String {
    let author = match about.author.trim() {
        "" => "NoteTypeSys",
        a => a,
    };
    let mut x = format!("<dc:creator>{}</dc:creator>", esc(author));
    for (tag, value) in [
        ("dc:subject", &about.subject),
        ("cp:keywords", &about.keywords),
        ("dc:description", &about.remarks),
    ] {
        if !value.trim().is_empty() {
            x += &format!("<{tag}>{}</{tag}>", esc(value.trim()));
        }
    }
    x
}

pub(super) fn structured_table_xml(tbl: &crate::engine::wordcraft::DocTable) -> String {
    let cols = tbl.col_count().max(1);
    let w_sum: f32 = if tbl.col_weights.len() == cols {
        tbl.col_weights.iter().sum::<f32>().max(0.1)
    } else {
        cols as f32
    };
    // Which lines the style draws: those around, between the rows and between the columns.
    let (around, across, along) = match tbl.style {
        DocTableStyle::Plain => (false, false, false),
        DocTableStyle::Lines => (false, true, false),
        DocTableStyle::Grid => (true, true, true),
        _ => (false, true, true),
    };
    let mut x = String::from("<w:tbl><w:tblPr><w:tblW w:w=\"9072\" w:type=\"dxa\"/><w:tblBorders>");
    for (side, on) in [
        ("top", around || across),
        ("left", around),
        ("bottom", around || across),
        ("right", around),
        ("insideH", across),
        ("insideV", along),
    ] {
        x += &if on {
            format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CCCCCC\"/>")
        } else {
            format!("<w:{side} w:val=\"none\" w:sz=\"0\" w:space=\"0\" w:color=\"auto\"/>")
        };
    }
    x += "</w:tblBorders></w:tblPr><w:tblGrid>";
    for ci in 0..cols {
        let w =
            (9072.0_f32 * tbl.col_weights.get(ci).copied().unwrap_or(1.0) / w_sum).round() as i32;
        x += &format!("<w:gridCol w:w=\"{w}\"/>");
    }
    x.push_str("</w:tblGrid>");
    for (ri, row) in tbl.rows.iter().enumerate() {
        let is_hdr = ri == 0 && tbl.header_row;
        let tr_pr = if is_hdr {
            "<w:trPr><w:tblHeader/></w:trPr>"
        } else {
            ""
        };
        x += &format!("<w:tr>{tr_pr}");
        for ci in 0..row.len() {
            let span = tbl.span_at(ri, ci);
            if span == 0 {
                continue;
            }
            let rspan = tbl.row_span_at(ri, ci);
            let gs = if span > 1 {
                format!("<w:gridSpan w:val=\"{span}\"/>")
            } else {
                String::new()
            };
            let vm = if rspan > 1 {
                "<w:vMerge w:val=\"restart\"/>"
            } else if rspan == 0 {
                "<w:vMerge/>"
            } else {
                ""
            };
            let look = tbl.look(ri, ci);
            let accent = is_hdr && tbl.style == DocTableStyle::Bold;
            let shd = if look.fill != 0 {
                let [r, g, b] = u32_rgb(look.fill);
                format!(
                    "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{r:02X}{g:02X}{b:02X}\"/>"
                )
            } else if accent {
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"2F6FEB\"/>".to_owned()
            } else if is_hdr && tbl.style != DocTableStyle::Plain {
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F2F4F8\"/>".to_owned()
            } else {
                String::new()
            };
            let valign = match look.valign {
                1 => "<w:vAlign w:val=\"center\"/>",
                2 => "<w:vAlign w:val=\"bottom\"/>",
                _ => "",
            };
            let jc = match look.align {
                1 => "<w:pPr><w:jc w:val=\"center\"/></w:pPr>",
                2 => "<w:pPr><w:jc w:val=\"right\"/></w:pPr>",
                _ => "",
            };
            let mut letters = look.style;
            if is_hdr {
                letters.flags |= BOLD;
            }
            if accent && letters.color == 0 {
                letters.color = 0xFFFF_FFFF;
            }
            let val = if rspan == 0 {
                String::new()
            } else {
                tbl.display_cell(ri, ci)
            };
            x += &format!("<w:tc><w:tcPr>{gs}{vm}{shd}{valign}</w:tcPr>");
            // A formula shows its result, which has one look.
            let mut own = tbl.cell_letters(ri, ci);
            if own.len() != val.chars().count() || tbl.rows[ri][ci] != val {
                own = vec![look.style; val.chars().count()];
            }
            let mut own = own.into_iter();
            for line in val.split('\n') {
                let mut runs: Vec<(CharStyle, String)> = Vec::new();
                for ch in line.chars() {
                    let mut style = own.next().unwrap_or(look.style);
                    style.flags |= letters.flags & BOLD;
                    if style.color == 0 {
                        style.color = letters.color;
                    }
                    match runs.last_mut() {
                        Some((last, text)) if *last == style => text.push(ch),
                        _ => runs.push((style, ch.to_string())),
                    }
                }
                own.next();
                x += &format!("<w:p>{jc}");
                for (style, text) in runs {
                    let pr = rpr(&style, &CharStyle::default());
                    let _ = write!(
                        x,
                        "<w:r>{pr}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                        esc(&text)
                    );
                }
                x += "</w:p>";
            }
            x += "</w:tc>";
        }
        x.push_str("</w:tr>");
    }
    x.push_str("</w:tbl>");
    x
}

pub(super) fn para_ppr_xml(
    pp: &crate::engine::wordcraft::ParaProps,
    meta: &FlowMeta,
    setup: &PageSetup,
) -> String {
    let mut ppr = String::new();
    match pp.heading_level {
        1 => ppr += "<w:pStyle w:val=\"Heading1\"/>",
        2 => ppr += "<w:pStyle w:val=\"Heading2\"/>",
        3 => ppr += "<w:pStyle w:val=\"Heading3\"/>",
        4 => ppr += "<w:pStyle w:val=\"Title\"/>",
        _ => {}
    }
    if setup.widow_orphan {
        ppr += "<w:widowControl/>";
    }
    if pp.keep_with_next {
        ppr += "<w:keepNext/>";
    }
    if pp.page_break_before {
        ppr += "<w:pageBreakBefore/>";
    }
    if pp.quote_bar || pp.borders != 0 {
        ppr += "<w:pBdr>";
        for (bit, side) in [(1u8, "top"), (4, "left"), (2, "bottom"), (8, "right")] {
            if bit == 4 && pp.quote_bar {
                ppr += "<w:left w:val=\"single\" w:sz=\"18\" w:space=\"8\" w:color=\"3B74C8\"/>";
            } else if pp.borders & bit != 0 {
                ppr += &format!(
                    "<w:{side} w:val=\"single\" w:sz=\"6\" w:space=\"4\" w:color=\"auto\"/>"
                );
            }
        }
        ppr += "</w:pBdr>";
    }
    if pp.shade != 0 {
        let [r, g, b] = u32_rgb(pp.shade);
        ppr +=
            &format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{r:02X}{g:02X}{b:02X}\"/>");
    }
    if !pp.tab_stops.is_empty() {
        ppr += "<w:tabs>";
        for ts in &pp.tab_stops {
            let val = crate::engine::wordcraft::TabStop::ooxml_align(ts.align);
            let pos = PageSetup::twips(ts.pos_mm.clamp(10.0, 200.0));
            ppr += &format!(
                "<w:tab w:val=\"{val}\" w:leader=\"{}\" w:pos=\"{pos}\"/>",
                ts.leader.ooxml_val()
            );
        }
        ppr += "</w:tabs>";
    }
    let before = (pp.space_before_pt.max(0.0) * 20.0).round() as i32;
    let after = (pp.space_after_pt.unwrap_or(setup.para_after_pt).max(0.0) * 20.0).round() as i32;
    let line = (meta.line_spacing * 240.0).round() as i32;
    ppr += &format!(
        "<w:spacing w:before=\"{before}\" w:after=\"{after}\" w:line=\"{line}\" w:lineRule=\"auto\"/>"
    );
    let ind_l = PageSetup::twips(pp.indent_left_mm.max(0.0));
    let ind_r = PageSetup::twips(pp.indent_right_mm.max(0.0));
    let ind_f = PageSetup::twips(pp.first_line_mm.max(0.0));
    if ind_l > 0 || ind_r > 0 || ind_f > 0 {
        ppr += &format!("<w:ind w:left=\"{ind_l}\" w:right=\"{ind_r}\" w:firstLine=\"{ind_f}\"/>");
    }
    let jc = ["left", "center", "right", "both"][pp.align.unwrap_or(meta.align).min(3) as usize];
    ppr += &format!("<w:jc w:val=\"{jc}\"/>");
    ppr
}

pub(super) fn para_runs_xml(
    text: &str,
    runs: &crate::engine::richtext::AttrRuns,
    base: &CharStyle,
    fn_defs: &[FootnoteDef],
    links_out: &mut Vec<(String, String)>,
    next_link_rid: &mut u32,
) -> String {
    // Fast inline link + footnote run emitter
    let chars: Vec<char> = text.chars().collect();
    let attrs = crate::engine::richtext::decode_runs(runs, chars.len());
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        // Detect footnote reference `[^id]`
        if chars[i] == '['
            && chars.get(i + 1) == Some(&'^')
            && let Some(close_rel) = chars[i + 2..].iter().position(|&x| x == ']')
        {
            let fid: String = chars[i + 2..i + 2 + close_rel].iter().collect();
            if let Some(pos) = fn_defs.iter().position(|d| d.id == fid) {
                out += &format!(
                    "<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteReference w:id=\"{}\"/></w:r>",
                    pos + 2
                );
                i += 2 + close_rel + 1;
                continue;
            }
        }
        // Detect Markdown hyperlink `[label](https://...)`
        if chars[i] == '['
            && let Some(rb_rel) = chars[i + 1..].iter().position(|&x| x == ']')
            && chars.get(i + 1 + rb_rel + 1) == Some(&'(')
            && let Some(rp_rel) = chars[i + 1 + rb_rel + 2..].iter().position(|&x| x == ')')
        {
            let lbl: String = chars[i + 1..i + 1 + rb_rel].iter().collect();
            let url: String = chars[i + 1 + rb_rel + 2..i + 1 + rb_rel + 2 + rp_rel]
                .iter()
                .collect();
            if url.starts_with("http://") || url.starts_with("https://") {
                let rid = format!("rId{}", *next_link_rid);
                *next_link_rid += 1;
                links_out.push((rid.clone(), url));
                out += &format!(
                    "<w:hyperlink r:id=\"{rid}\"><w:r><w:rPr><w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:hyperlink>",
                    esc(&lbl)
                );
                i += 1 + rb_rel + 2 + rp_rel + 1;
                continue;
            }
        }

        let st = attrs.get(i).copied().unwrap_or_default();
        let mut j = i + 1;
        while j < chars.len() && attrs.get(j).copied().unwrap_or_default() == st && chars[j] != '['
        {
            j += 1;
        }
        let mut seg = String::with_capacity(j - i);
        let mut run_body = String::new();
        for &c in &chars[i..j] {
            if c == '\t' {
                if !seg.is_empty() {
                    run_body += &format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(&seg));
                    seg.clear();
                }
                run_body += "<w:tab/>";
            } else {
                seg.push(c);
            }
        }
        if !seg.is_empty() {
            run_body += &format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(&seg));
        }
        out += &format!("<w:r>{}{run_body}</w:r>", rpr(&st, base));
        i = j;
    }
    out
}

pub(super) fn drawing_anchor_xml(
    rid: &str,
    doc_pr_id: u32,
    name: &str,
    cx_emu: i64,
    cy_emu: i64,
    right_side: bool,
) -> String {
    let h_align = if right_side { "right" } else { "left" };
    format!(
        "<w:r><w:drawing><wp:anchor distT=\"0\" distB=\"0\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"251658240\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">\
         <wp:simplePos x=\"0\" y=\"0\"/>\
         <wp:positionH relativeFrom=\"column\"><wp:align>{h_align}</wp:align></wp:positionH>\
         <wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>0</wp:posOffset></wp:positionV>\
         <wp:extent cx=\"{cx_emu}\" cy=\"{cy_emu}\"/>\
         <wp:wrapSquare wrapText=\"bothSides\"/>\
         <wp:docPr id=\"{doc_pr_id}\" name=\"{}\"/>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
         <pic:pic><pic:nvPicPr><pic:cNvPr id=\"{doc_pr_id}\" name=\"{}\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx_emu}\" cy=\"{cy_emu}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
         </a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>",
        esc(name),
        esc(name)
    )
}

pub(super) fn drawing_inline_xml(
    rid: &str,
    doc_pr_id: u32,
    name: &str,
    cx_emu: i64,
    cy_emu: i64,
) -> String {
    format!(
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
         <wp:extent cx=\"{cx_emu}\" cy=\"{cy_emu}\"/>\
         <wp:docPr id=\"{doc_pr_id}\" name=\"{}\"/>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
         <pic:pic><pic:nvPicPr><pic:cNvPr id=\"{doc_pr_id}\" name=\"{}\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx_emu}\" cy=\"{cy_emu}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
         </a:graphicData></a:graphic></wp:inline></w:drawing></w:r>",
        esc(name),
        esc(name)
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn blocks_document_xml(
    text_flat: &str,
    meta: &FlowMeta,
    setup: &PageSetup,
    word_data: &crate::engine::wordcraft::WordDocumentData,
    assets: &crate::model::archive::NotebookAssets,
    media_out: &mut Vec<(String, String, Vec<u8>)>,
    links_out: &mut Vec<(String, String)>,
    charts_out: &mut Vec<(String, String, String)>,
) -> String {
    use crate::engine::wordcraft::{DocBlock, FormControlKind, ImageWrap, latex_to_omml};
    let defs = footnote_defs(text_flat);
    let mut body = String::with_capacity(word_data.blocks.len() * 160 + 256);
    let mut next_rid = 20u32;
    let mut active_setup = setup.clone();

    for blk in &word_data.blocks {
        match blk {
            DocBlock::Float(f) => body += &float_xml(f),
            DocBlock::Paragraph {
                text, runs, props, ..
            } => {
                if text.trim_start().starts_with("[^") && text.contains("]:") {
                    continue;
                }
                let mut pp = props.clone();
                let trimmed = text.trim_start();
                let ilvl = ((pp.indent_left_mm / 10.0).round() as u8).min(1);
                let (clean, num_pr) = if let Some(rest) = trimmed
                    .strip_prefix("• ")
                    .or_else(|| trimmed.strip_prefix("◦ "))
                    .or_else(|| trimmed.strip_prefix("▪ "))
                {
                    (
                        rest,
                        format!(
                            "<w:numPr><w:ilvl w:val=\"{ilvl}\"/><w:numId w:val=\"1\"/></w:numPr>"
                        ),
                    )
                } else if let Some((head, rest)) = trimmed.split_once(". ")
                    && !head.is_empty()
                    && head.len() <= 6
                    && head.chars().all(|c| c.is_ascii_digit() || c == '.')
                {
                    (
                        rest,
                        format!(
                            "<w:numPr><w:ilvl w:val=\"{ilvl}\"/><w:numId w:val=\"2\"/></w:numPr>"
                        ),
                    )
                } else if pp.heading_level == 0 && trimmed.starts_with("# ") {
                    pp.heading_level = 1;
                    (trimmed.strip_prefix("# ").unwrap_or(trimmed), String::new())
                } else if pp.heading_level == 0 && trimmed.starts_with("## ") {
                    pp.heading_level = 2;
                    (
                        trimmed.strip_prefix("## ").unwrap_or(trimmed),
                        String::new(),
                    )
                } else if pp.heading_level == 0 && trimmed.starts_with("### ") {
                    pp.heading_level = 3;
                    (
                        trimmed.strip_prefix("### ").unwrap_or(trimmed),
                        String::new(),
                    )
                } else {
                    (text.as_str(), String::new())
                };
                let ppr = format!("{num_pr}{}", para_ppr_xml(&pp, meta, &active_setup));
                let base = match pp.heading_level {
                    1 => ParaStyle::Heading(1).signature(),
                    2 => ParaStyle::Heading(2).signature(),
                    3 => ParaStyle::Heading(3).signature(),
                    4 => ParaStyle::Title.signature(),
                    _ => CharStyle::default(),
                };
                let eff_runs = if clean == text.as_str() {
                    runs.as_slice()
                } else {
                    &[]
                };
                let r_xml = para_runs_xml(
                    clean,
                    &eff_runs.to_vec(),
                    &base,
                    &defs,
                    links_out,
                    &mut next_rid,
                );
                body += &format!("<w:p><w:pPr>{ppr}</w:pPr>{r_xml}</w:p>");
            }
            DocBlock::Table(tbl) => {
                if !tbl.caption.trim().is_empty() {
                    body += &format!(
                        "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                        esc(&tbl.caption)
                    );
                }
                body += &structured_table_xml(tbl);
            }
            DocBlock::Image {
                id,
                asset_key,
                width_pct,
                wrap,
                side_note,
                caption,
                ..
            } => {
                if let Some(arc_bytes) = assets.files.get(asset_key) {
                    let ext = if asset_key.to_ascii_lowercase().ends_with(".jpg")
                        || asset_key.to_ascii_lowercase().ends_with(".jpeg")
                    {
                        "jpeg"
                    } else {
                        "png"
                    };
                    let rid = format!("rId{next_rid}");
                    let fname = format!("media/image{next_rid}.{ext}");
                    next_rid += 1;
                    let (iw, ih) = image::load_from_memory(arc_bytes)
                        .map(|im| (im.width().max(1), im.height().max(1)))
                        .unwrap_or((640, 400));
                    // Never wider or taller than the room between the margins.
                    let (paper, m) = (active_setup.paper_mm(), active_setup.safe_margins_mm());
                    let (room_w, room_h) = (paper.0 - m[1] - m[3], paper.1 - m[0] - m[2] - 12.0);
                    let widest = room_h * iw as f32 / ih as f32;
                    let cx_mm = (room_w * width_pct.clamp(0.05, 1.0)).min(widest);
                    let cx_emu = (cx_mm * 36_000.0).round() as i64;
                    let cy_emu = (cx_emu as f64 * (ih as f64 / iw as f64)).round() as i64;
                    let mut draw_xml = match wrap {
                        ImageWrap::Inline => {
                            drawing_inline_xml(&rid, *id, asset_key, cx_emu, cy_emu)
                        }
                        ImageWrap::FloatLeft => {
                            drawing_anchor_xml(&rid, *id, asset_key, cx_emu, cy_emu, false)
                        }
                        ImageWrap::FloatRight => {
                            drawing_anchor_xml(&rid, *id, asset_key, cx_emu, cy_emu, true)
                        }
                    };
                    if let Some(alt) = word_data
                        .alts
                        .get(asset_key)
                        .filter(|a| !a.trim().is_empty())
                    {
                        let with = format!("<wp:docPr descr=\"{}\" ", esc(alt));
                        draw_xml = draw_xml.replacen("<wp:docPr ", &with, 1);
                    }
                    let side_xml = if !side_note.trim().is_empty() && *wrap != ImageWrap::Inline {
                        format!(
                            "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                            esc(side_note)
                        )
                    } else {
                        String::new()
                    };
                    body += &format!(
                        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>{draw_xml}{side_xml}</w:p>"
                    );
                    media_out.push((rid, fname, arc_bytes.to_vec()));
                }
                if !caption.trim().is_empty() {
                    body += &format!(
                        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                        esc(caption)
                    );
                }
            }
            DocBlock::Equation { latex, caption, .. } => {
                body += &format!(
                    "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>{}</w:p>",
                    latex_to_omml(latex)
                );
                if !caption.trim().is_empty() {
                    body += &format!(
                        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                        esc(caption)
                    );
                }
            }
            DocBlock::Chart(ch) => {
                let rid = format!("rId{next_rid}");
                let fname = format!("charts/chart{next_rid}.xml");
                next_rid += 1;
                charts_out.push((rid.clone(), fname, chart_space_xml(ch)));
                body += &format!(
                    "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing><wp:inline>\
                     <wp:extent cx=\"4572000\" cy=\"2743200\"/><wp:docPr id=\"{}\" name=\"{}\"/>\
                     <a:graphic><a:graphicData uri=\"{C_NS}\"><c:chart xmlns:c=\"{C_NS}\" xmlns:r=\"{REL_NS}\" r:id=\"{rid}\"/>\
                     </a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
                    ch.id,
                    esc(&ch.title)
                );
            }
            DocBlock::SmartArt(sa) => {
                let mut tbl =
                    crate::engine::wordcraft::DocTable::new(sa.id, 1, sa.nodes.len().clamp(1, 8));
                tbl.header_row = true;
                tbl.rows[0] = sa.nodes.iter().take(8).cloned().collect();
                tbl.ensure_grid_invariants();
                body += &format!(
                    "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{} ({})</w:t></w:r></w:p>",
                    esc(&sa.title),
                    sa.kind.label()
                );
                body += &structured_table_xml(&tbl);
            }
            DocBlock::WordArt(wa) => {
                let hps = (u16::from(wa.size_pt) * 2).clamp(32, 120);
                body += &format!(
                    "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val=\"{hps}\"/><w:shadow/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    esc(&wa.text)
                );
            }
            DocBlock::FormControl(fc) => {
                let display = match &fc.kind {
                    FormControlKind::Checkbox { checked } => {
                        format!("[{}] {}", if *checked { "x" } else { " " }, fc.label)
                    }
                    FormControlKind::Dropdown { options, selected } => format!(
                        "{}: {}",
                        fc.label,
                        options.get(*selected).map(String::as_str).unwrap_or("")
                    ),
                    FormControlKind::DatePicker { iso_date } => format!("{}: {iso_date}", fc.label),
                    FormControlKind::TextField { value, placeholder } => format!(
                        "{}: {}",
                        fc.label,
                        if value.is_empty() { placeholder } else { value }
                    ),
                };
                body += &format!(
                    "<w:sdt><w:sdtPr><w:alias w:val=\"{}\"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:sdtContent></w:sdt>",
                    esc(&fc.label),
                    esc(&display)
                );
            }
            DocBlock::PageBreak { .. } => {
                body += "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>";
            }
            DocBlock::SectionBreak {
                next_page,
                landscape,
                columns,
                ..
            } => {
                let prev_sect = sect_pr(&active_setup);
                let sb_type = if *next_page {
                    ""
                } else {
                    "<w:type w:val=\"continuous\"/>"
                };
                let injected = prev_sect.replace("<w:sectPr>", &format!("<w:sectPr>{sb_type}"));
                body += &format!("<w:p><w:pPr>{injected}</w:pPr></w:p>");
                if let Some(l) = landscape {
                    active_setup.landscape = *l;
                }
                if let Some(c) = columns {
                    active_setup.columns = (*c).clamp(1, 3);
                }
            }
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"{W_NS}\" xmlns:r=\"{REL_NS}\" xmlns:m=\"{M_NS}\" xmlns:wp=\"{WP_NS}\" xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" xmlns:a=\"{A_NS}\" xmlns:pic=\"{PIC_NS}\" xmlns:c=\"{C_NS}\"><w:body>{body}{}</w:body></w:document>",
        sect_pr(&active_setup)
    )
}

pub(super) fn comments_xml(comments: &[crate::engine::wordcraft::DocComment]) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:comments xmlns:w=\"{W_NS}\">"
    );
    for c in comments {
        x += &format!(
            "<w:comment w:id=\"{}\" w:author=\"{}\"><w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:comment>",
            c.id,
            esc(&c.author),
            esc(&c.body)
        );
    }
    x.push_str("</w:comments>");
    x
}

/// Write a full-fidelity `.docx` package including per-character runs, real `word/media/*` binary images,
/// native OMML `<m:oMath>` equations, merged tables (`gridSpan` + `vMerge`), `<w:sdt>` form controls,
/// tab stops, comments, tracked changes, watermarks & page borders.
pub fn to_docx_full(
    title: &str,
    text: &str,
    attrs: &[CharStyle],
    meta: &FlowMeta,
    setup: &PageSetup,
    word_data: &crate::engine::wordcraft::WordDocumentData,
    assets: &crate::model::archive::NotebookAssets,
) -> Result<Vec<u8>, String> {
    let has_header = !setup.header.trim().is_empty() || !setup.watermark.trim().is_empty();
    let has_footer = !setup.footer.trim().is_empty();
    let has_comments = !word_data.comments.is_empty();
    let date = chrono::Local::now().format("%-d %B %Y").to_string();

    let mut media_parts: Vec<(String, String, Vec<u8>)> = Vec::new();
    let mut link_parts: Vec<(String, String)> = Vec::new();
    let mut chart_parts: Vec<(String, String, String)> = Vec::new();
    let mut doc_xml = if !word_data.blocks.is_empty() {
        blocks_document_xml(
            text,
            meta,
            setup,
            word_data,
            assets,
            &mut media_parts,
            &mut link_parts,
            &mut chart_parts,
        )
    } else {
        document_xml(text, attrs, meta, setup)
    };

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut put = |name: &str, body: &[u8]| -> Result<(), String> {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(body).map_err(|e| e.to_string())
    };
    let mut overrides = String::new();
    let mut extra_rels = String::new();
    if has_header {
        overrides += "<Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>";
        extra_rels += "<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>";
    }
    if has_footer {
        overrides += "<Override PartName=\"/word/footer1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/>";
        extra_rels += "<Relationship Id=\"rId4\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer1.xml\"/>";
    }
    if has_comments {
        overrides += "<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>";
        extra_rels += "<Relationship Id=\"rId5\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>";
    }
    for (rid, fname, _) in &media_parts {
        extra_rels += &format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{fname}\"/>"
        );
    }
    for (rid, url) in &link_parts {
        extra_rels += &format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            esc(url)
        );
    }
    overrides += "<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>";
    extra_rels += "<Relationship Id=\"rId6\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>";
    let has_first_hdr = setup.different_first_page && !setup.first_header.trim().is_empty();
    let has_first_ftr = setup.different_first_page && !setup.first_footer.trim().is_empty();
    let has_even_hdr = setup.different_odd_even && !setup.even_header.trim().is_empty();
    let has_even_ftr = setup.different_odd_even && !setup.even_footer.trim().is_empty();
    if setup.different_odd_even || setup.hyphenation {
        overrides += "<Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>";
        extra_rels += "<Relationship Id=\"rId7\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>";
    }
    if has_first_hdr {
        overrides += "<Override PartName=\"/word/header2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>";
        extra_rels += "<Relationship Id=\"rId8\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header2.xml\"/>";
    }
    if has_first_ftr {
        overrides += "<Override PartName=\"/word/footer2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/>";
        extra_rels += "<Relationship Id=\"rId9\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer2.xml\"/>";
    }
    if has_even_hdr {
        overrides += "<Override PartName=\"/word/header3.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>";
        extra_rels += "<Relationship Id=\"rId10\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header3.xml\"/>";
    }
    if has_even_ftr {
        overrides += "<Override PartName=\"/word/footer3.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/>";
        extra_rels += "<Relationship Id=\"rId11\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer3.xml\"/>";
    }
    for (rid, fname, _) in &chart_parts {
        overrides += &format!(
            "<Override PartName=\"/word/{fname}\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"
        );
        extra_rels += &format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"{fname}\"/>"
        );
    }
    let media_defaults = if media_parts.is_empty() {
        ""
    } else {
        "<Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>"
    };

    put(
        "[Content_Types].xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{media_defaults}<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>{overrides}</Types>").as_bytes(),
    )?;
    put(
        "_rels/.rels",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>",
    )?;
    put(
        "word/_rels/document.xml.rels",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>{extra_rels}</Relationships>").as_bytes(),
    )?;
    put(
        "docProps/core.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title>{}</cp:coreProperties>", esc(title), about_xml(&word_data.about)).as_bytes(),
    )?;
    put(
        "word/styles.xml",
        styles_xml(meta, word_data.theme).as_bytes(),
    )?;

    let mut extras = String::new();
    if word_data.blocks.is_empty() {
        for tbl in &word_data.tables {
            if !tbl.caption.trim().is_empty() {
                extras += &format!(
                    "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    esc(&tbl.caption)
                );
            }
            extras += &structured_table_xml(tbl);
        }
    }
    if word_data.track_changes
        && let Some(base) = &word_data.baseline_text
    {
        let revs = crate::engine::wordcraft::compare_documents(base, text, "NoteTypeSys", &date);
        for r in revs {
            if !r.before.is_empty() {
                extras += &format!(
                    "<w:p><w:del w:id=\"{}\" w:author=\"NoteTypeSys\"><w:r><w:delText xml:space=\"preserve\">{}</w:delText></w:r></w:del></w:p>",
                    r.id * 2,
                    esc(&r.before)
                );
            }
            if !r.after.is_empty() {
                extras += &format!(
                    "<w:p><w:ins w:id=\"{}\" w:author=\"NoteTypeSys\"><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:ins></w:p>",
                    r.id * 2 + 1,
                    esc(&r.after)
                );
            }
        }
    }
    if has_comments {
        extras += "<w:p>";
        for c in &word_data.comments {
            extras += &format!("<w:r><w:commentReference w:id=\"{}\"/></w:r>", c.id);
        }
        extras += "</w:p>";
    }
    if !extras.is_empty()
        && let Some(pos) = doc_xml.rfind("<w:sectPr>")
    {
        doc_xml.insert_str(pos, &extras);
    }
    put("word/document.xml", doc_xml.as_bytes())?;
    if has_header {
        let hdr_tmpl = if setup.header.trim().is_empty() {
            format!("[{}]", setup.watermark.trim())
        } else {
            setup.header.clone()
        };
        put(
            "word/header1.xml",
            header_footer_xml("hdr", &hdr_tmpl, title, &date).as_bytes(),
        )?;
    }
    if has_footer {
        put(
            "word/footer1.xml",
            header_footer_xml("ftr", &setup.footer, title, &date).as_bytes(),
        )?;
    }
    if has_first_hdr {
        put(
            "word/header2.xml",
            header_footer_xml("hdr", &setup.first_header, title, &date).as_bytes(),
        )?;
    }
    if has_first_ftr {
        put(
            "word/footer2.xml",
            header_footer_xml("ftr", &setup.first_footer, title, &date).as_bytes(),
        )?;
    }
    if has_even_hdr {
        put(
            "word/header3.xml",
            header_footer_xml("hdr", &setup.even_header, title, &date).as_bytes(),
        )?;
    }
    if has_even_ftr {
        put(
            "word/footer3.xml",
            header_footer_xml("ftr", &setup.even_footer, title, &date).as_bytes(),
        )?;
    }
    if has_comments {
        put(
            "word/comments.xml",
            comments_xml(&word_data.comments).as_bytes(),
        )?;
    }
    for (_, fname, bytes) in &media_parts {
        put(&format!("word/{fname}"), bytes)?;
    }
    put("word/numbering.xml", numbering_xml().as_bytes())?;
    if setup.different_odd_even || setup.hyphenation {
        // Schema order: autoHyphenation comes before evenAndOddHeaders.
        let hyphenation = if setup.hyphenation {
            "<w:autoHyphenation/>"
        } else {
            ""
        };
        let odd_even = if setup.different_odd_even {
            "<w:evenAndOddHeaders/>"
        } else {
            ""
        };
        let sxml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"{W_NS}\">{hyphenation}{odd_even}</w:settings>"
        );
        put("word/settings.xml", sxml.as_bytes())?;
    }
    for (_, fname, cxml) in &chart_parts {
        put(&format!("word/{fname}"), cxml.as_bytes())?;
    }
    put(
        "word/footnotes.xml",
        footnotes_xml(&footnote_defs(text)).as_bytes(),
    )?;
    for (part_name, raw_bytes) in &word_data.passthrough_parts {
        let is_core = matches!(
            part_name.as_str(),
            "[Content_Types].xml"
                | "_rels/.rels"
                | "word/_rels/document.xml.rels"
                | "docProps/core.xml"
                | "word/styles.xml"
                | "word/document.xml"
                | "word/header1.xml"
                | "word/footer1.xml"
                | "word/comments.xml"
                | "word/footnotes.xml"
                | "word/numbering.xml"
        ) || part_name.starts_with("word/media/")
            || part_name.starts_with("word/charts/");
        if !is_core {
            let _ = put(part_name, raw_bytes);
        }
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

// ---- reading -----------------------------------------------------------------------------------

pub(super) fn w<'a, 'b>(n: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

pub(super) fn w_val<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == "val")
        .map(|a| a.value())
}

/// A boolean run property: present and not explicitly off.
pub(super) fn on(rpr: Node, name: &str) -> bool {
    w(rpr, name).is_some_and(|n| !matches!(w_val(n), Some("0" | "false" | "off")))
}

/// A text box or a shape, placed from the corner of the paper.
fn float_xml(f: &crate::engine::wordcraft::Floating) -> String {
    use crate::engine::wordcraft::FloatShape;
    let emu = |mm: f32| (mm.clamp(-2000.0, 2000.0) * 36_000.0).round() as i64;
    let (x, y, cx, cy) = (emu(f.x_mm), emu(f.y_mm), emu(f.w_mm), emu(f.h_mm));
    let paint = |color: u32| {
        if color == 0 {
            "<a:noFill/>".to_owned()
        } else {
            let rgb = color & 0xFF_FFFF;
            format!("<a:solidFill><a:srgbClr val=\"{rgb:06X}\"/></a:solidFill>")
        }
    };
    let head = if f.shape == FloatShape::Arrow {
        "<a:tailEnd type=\"triangle\"/>"
    } else {
        ""
    };
    let mut words = String::new();
    if f.shape.holds_text() && !f.text.is_empty() {
        words.push_str("<wps:txbx><w:txbxContent>");
        for line in f.text.split('\n') {
            let line = esc(line);
            let _ = write!(
                words,
                "<w:p><w:r><w:t xml:space=\"preserve\">{line}</w:t></w:r></w:p>"
            );
        }
        words.push_str("</w:txbxContent></wps:txbx>");
    }
    let id = 5000 + f.id;
    let behind = u8::from(f.behind);
    let name = f.shape.label();
    let preset = f.shape.preset();
    let (fill, line) = (paint(f.fill), paint(f.line));
    format!(
        "<w:p><w:r><w:drawing><wp:anchor distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" simplePos=\"0\" \
         relativeHeight=\"251659264\" behindDoc=\"{behind}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">\
         <wp:simplePos x=\"0\" y=\"0\"/>\
         <wp:positionH relativeFrom=\"page\"><wp:posOffset>{x}</wp:posOffset></wp:positionH>\
         <wp:positionV relativeFrom=\"page\"><wp:posOffset>{y}</wp:posOffset></wp:positionV>\
         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:wrapNone/><wp:docPr id=\"{id}\" name=\"{name} {id}\"/>\
         <a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
         <wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
         <a:prstGeom prst=\"{preset}\"><a:avLst/></a:prstGeom>{fill}<a:ln w=\"12700\">{line}{head}</a:ln></wps:spPr>\
         {words}<wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"
    )
}
