//! Word to text documents.

use super::*;

/// How a cell looks, from its own settings and those of its first letters.
fn cell_look(tc: Node, tc_pr: Option<Node>) -> crate::engine::wordcraft::CellLook {
    let mut look = crate::engine::wordcraft::CellLook::default();
    let named = |n: Option<Node>, name: &str| {
        n.and_then(|n| w(n, name))
            .and_then(w_val)
            .map(str::to_owned)
    };
    let fill = tc_pr.and_then(|p| w(p, "shd")).and_then(|s| {
        let v = s.attributes().find(|a| a.name() == "fill")?;
        (v.value().len() == 6).then(|| u32::from_str_radix(v.value(), 16).ok())?
    });
    // White is what an uncoloured cell looks like, and the head's own shade is the table's.
    look.fill = fill
        .filter(|f| *f != 0xFF_FFFF && *f != 0xF2_F4F8)
        .map_or(0, |f| 0xFF00_0000 | f);
    look.valign = match named(tc_pr, "vAlign").as_deref() {
        Some("center") => 1,
        Some("bottom") => 2,
        _ => 0,
    };
    let p = w(tc, "p");
    look.align = match named(p.and_then(|p| w(p, "pPr")), "jc").as_deref() {
        Some("center") => 1,
        Some("right" | "end") => 2,
        _ => 0,
    };
    if let Some(pr) = p.and_then(|p| w(p, "r")).and_then(|r| w(r, "rPr")) {
        apply_rpr(pr, &mut look.style);
    }
    let mut letters: Vec<CharStyle> = Vec::new();
    let named_p = |n: &Node| n.is_element() && n.tag_name().name() == "p";
    for (i, p) in tc.descendants().filter(named_p).enumerate() {
        if i > 0 {
            letters.push(letters.last().copied().unwrap_or(look.style));
        }
        for t in p.descendants().filter(|d| d.tag_name().name() == "t") {
            let mut style = CharStyle::default();
            if let Some(pr) = t.parent().and_then(|r| w(r, "rPr")) {
                apply_rpr(pr, &mut style);
            }
            let count = t.text().map_or(0, |s| s.chars().count());
            letters.extend(std::iter::repeat_n(style, count));
        }
    }
    if letters.windows(2).any(|w| w[0] != w[1]) {
        look.runs = crate::engine::richtext::encode_runs(&letters);
    }
    look
}

pub(super) fn apply_rpr(rpr: Node, c: &mut CharStyle) {
    if on(rpr, "b") {
        c.flags |= BOLD;
    }
    if on(rpr, "i") {
        c.flags |= ITALIC;
    }
    if on(rpr, "strike") {
        c.flags |= STRIKE;
    }
    if on(rpr, "smallCaps") {
        c.flags |= SMALL_CAPS;
    }
    if let Some(u) = w(rpr, "u").filter(|n| w_val(*n) != Some("none")) {
        let kind = match w_val(u).unwrap_or("single") {
            "double" | "wavyDouble" => 1,
            "dotted" | "dottedHeavy" => 2,
            v if v.contains("ash") => 3,
            "wave" | "wavyHeavy" => 4,
            "thick" => 5,
            _ => 0,
        };
        c.set_line_below(kind);
    }
    if on(rpr, "caps") {
        c.fx |= CAPS;
    }
    if on(rpr, "dstrike") {
        c.flags |= STRIKE;
        c.fx |= DOUBLE_STRIKE;
    }
    if on(rpr, "vanish") {
        c.fx |= HIDDEN;
    }
    match w(rpr, "vertAlign").and_then(w_val) {
        Some("superscript") => c.flags |= SUPER,
        Some("subscript") => c.flags |= SUB,
        _ => {}
    }
    if let Some(v) = w(rpr, "color").and_then(w_val).and_then(parse_hex) {
        c.color = v;
    }
    if let Some(sz) = w(rpr, "sz")
        .and_then(w_val)
        .and_then(|v| v.parse::<u32>().ok())
    {
        c.set_half_points(sz.min(510) as u16);
    }
    if let Some(sp) = w(rpr, "spacing")
        .and_then(w_val)
        .and_then(|v| v.parse::<i32>().ok())
    {
        c.spacing = (sp / 2).clamp(-127, 127) as i8;
    }
    if let Some(shd) = w(rpr, "shd")
        .and_then(|n| {
            n.attributes()
                .find(|a| a.name() == "fill")
                .map(|a| a.value())
        })
        .and_then(parse_hex)
    {
        c.bg = shd;
    } else if let Some(h) = w(rpr, "highlight").and_then(w_val) {
        c.bg = match h {
            "yellow" => rgb_u32([255, 255, 0]),
            "green" => rgb_u32([0, 255, 0]),
            "cyan" => rgb_u32([0, 255, 255]),
            "magenta" => rgb_u32([255, 0, 255]),
            "lightGray" => rgb_u32([211, 211, 211]),
            _ => c.bg,
        };
    }
    if let Some(f) = w(rpr, "rFonts").and_then(|n| {
        n.attributes()
            .find(|a| a.name() == "ascii")
            .map(|a| a.value())
    }) {
        let id = font_id(f);
        if id != 0 {
            c.font = id;
        }
    }
}

/// Plain text and formatting from `word/document.xml`.
pub fn parse_document(xml: &str) -> Result<(String, Vec<CharStyle>, FlowMeta), String> {
    parse_with(xml, &StyleNames::default())
}

/// The names of styles by their ids. Word in other languages gives its headings ids such as `1` or
/// `berschrift1`, but the names stay English in the file.
type StyleNames = rustc_hash::FxHashMap<String, String>;

fn style_names(zip: &mut ZipArchive<Cursor<&[u8]>>) -> StyleNames {
    let xml = read_docx_entry_bounded(zip, "word/styles.xml").unwrap_or_default();
    let Ok(doc) = Document::parse(&xml) else {
        return StyleNames::default();
    };
    doc.root_element()
        .children()
        .filter(|n| n.tag_name().name() == "style")
        .filter_map(|n| {
            let id = n.attributes().find(|a| a.name() == "styleId")?.value();
            let name = w(n, "name").and_then(w_val)?;
            // `heading 1` is what an English Word calls `Heading1`.
            let mut english = String::new();
            for part in name.split_whitespace() {
                let mut c = part.chars();
                english.extend(c.next().map(|c| c.to_ascii_uppercase()));
                english.push_str(c.as_str());
            }
            ParaStyle::from_word_id(&english)?;
            Some((id.to_owned(), english))
        })
        .collect()
}

fn parse_with(xml: &str, names: &StyleNames) -> Result<(String, Vec<CharStyle>, FlowMeta), String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let mut text = String::new();
    let mut attrs: Vec<CharStyle> = Vec::new();
    let mut meta = FlowMeta::default();
    let mut first = true;
    for p in doc
        .descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "p" | "tbl"))
    {
        // Paragraphs of text boxes or deleted content are not body text; table cells are read
        // through their table.
        if p.ancestors()
            .any(|a| a.is_element() && matches!(a.tag_name().name(), "txbxContent" | "del" | "tc"))
        {
            continue;
        }
        if p.tag_name().name() == "tbl" {
            let sig = ParaStyle::Table.signature();
            let rows: Vec<Vec<String>> = p
                .children()
                .filter(|r| r.is_element() && r.tag_name().name() == "tr")
                .map(|r| {
                    r.children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "tc")
                        .map(|c| {
                            c.descendants()
                                .filter(|n| {
                                    n.is_element() && matches!(n.tag_name().name(), "t" | "tab")
                                })
                                .filter(|n| {
                                    !n.ancestors()
                                        .any(|a| a.is_element() && a.tag_name().name() == "del")
                                })
                                .map(|n| {
                                    if n.tag_name().name() == "tab" {
                                        " ".to_owned()
                                    } else {
                                        n.text().unwrap_or("").replace('|', "\\|")
                                    }
                                })
                                .collect::<String>()
                                .trim()
                                .to_owned()
                        })
                        .collect()
                })
                .collect();
            let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            for (ri, row) in rows.iter().enumerate() {
                if !first {
                    text.push('\n');
                    attrs.push(CharStyle::default());
                }
                first = false;
                let line = format!(
                    "| {} |",
                    (0..cols)
                        .map(|c| row.get(c).cloned().unwrap_or_default())
                        .collect::<Vec<_>>()
                        .join(" | ")
                );
                for ch in line.chars() {
                    text.push(ch);
                    attrs.push(sig);
                }
                if ri == 0 {
                    let sep = format!("\n| {} |", vec!["---"; cols].join(" | "));
                    for (k, ch) in sep.chars().enumerate() {
                        text.push(ch);
                        attrs.push(if k == 0 { CharStyle::default() } else { sig });
                    }
                }
            }
            continue;
        }
        if !first {
            text.push('\n');
            attrs.push(CharStyle::default());
        }
        let ppr = w(p, "pPr");
        let style = ppr
            .and_then(|n| w(n, "pStyle"))
            .and_then(w_val)
            .and_then(|id| ParaStyle::from_word_id(names.get(id).map_or(id, |n| n)))
            .unwrap_or(ParaStyle::Normal);
        if first && let Some(ppr) = ppr {
            meta.align = match w(ppr, "jc").and_then(w_val) {
                Some("center") => 1,
                Some("right") | Some("end") => 2,
                Some("both") | Some("distribute") => 3,
                _ => 0,
            };
            if let Some(l) = w(ppr, "spacing")
                .and_then(|n| {
                    n.attributes()
                        .find(|a| a.name() == "line")
                        .map(|a| a.value())
                })
                .and_then(|v| v.parse::<f32>().ok())
            {
                meta.line_spacing = (l / 240.0).clamp(0.8, 3.0);
            }
        }
        first = false;
        let base = style.signature();
        // Text nodes in document order. Most files wrap them in runs, but lenient files put them
        // straight in the paragraph; formatting comes from the enclosing run when there is one.
        for t in p.descendants().filter(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "t" | "tab" | "br" | "cr" | "footnoteReference"
                )
        }) {
            // Text inside a tracked deletion is not part of the document any more.
            if t.ancestors()
                .any(|a| a.is_element() && a.tag_name().name() == "del")
            {
                continue;
            }
            let mut c = base;
            if let Some(rp) = t
                .ancestors()
                .find(|a| a.is_element() && a.tag_name().name() == "r")
                .and_then(|r| w(r, "rPr"))
            {
                apply_rpr(rp, &mut c);
            }
            let piece: String = match t.tag_name().name() {
                "t" => t.text().unwrap_or("").to_owned(),
                "tab" => "\t".to_owned(),
                "footnoteReference" => format!(
                    "[^{}]",
                    t.attributes()
                        .find(|a| a.name() == "id")
                        .map(|a| a.value())
                        .unwrap_or("0")
                ),
                _ => "\n".to_owned(),
            };
            for ch in piece.chars() {
                text.push(ch);
                attrs.push(if ch == '\n' { CharStyle::default() } else { c });
            }
        }
    }
    Ok((text, attrs, meta))
}

pub(super) fn part_text_with_fields(xml: &str) -> String {
    let Ok(doc) = Document::parse(xml) else {
        return String::new();
    };
    let mut out = String::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        match n.tag_name().name() {
            "t" => {
                // The cached result inside a PAGE/NUMPAGES field is not text.
                if n.ancestors()
                    .any(|a| a.is_element() && a.tag_name().name() == "fldSimple")
                {
                    continue;
                }
                out.push_str(n.text().unwrap_or(""));
            }
            "fldSimple" => {
                let instr = n
                    .attributes()
                    .find(|a| a.name() == "instr")
                    .map(|a| a.value())
                    .unwrap_or("");
                if instr.contains("NUMPAGES") {
                    out.push_str("{pages}");
                } else if instr.contains("PAGE") {
                    out.push_str("{page}");
                }
            }
            "instrText" => {
                let t = n.text().unwrap_or("");
                if t.contains("NUMPAGES") {
                    out.push_str("{pages}");
                } else if t.contains("PAGE") {
                    out.push_str("{page}");
                }
            }
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// Hard per-part decompression cap for `.docx` XML streams (blocks zip-bomb OOM crashes).
pub(super) const MAX_DOCX_XML_BYTES: u64 = 32 * 1024 * 1024;

pub(super) fn read_docx_entry_bounded(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
) -> Result<String, String> {
    let entry = zip
        .by_name(name)
        .map_err(|_| format!("no {name} in the package"))?;
    let mut buf = Vec::with_capacity(entry.size().min(1024 * 1024) as usize);
    entry
        .take(MAX_DOCX_XML_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_DOCX_XML_BYTES {
        return Err(format!("DOCX entry `{name}` exceeds 32 MiB safety limit"));
    }
    String::from_utf8(buf).map_err(|e| e.to_string())
}

/// Page size, margins, columns, header and footer from a `.docx` package.
pub fn page_setup_from_docx(bytes: &[u8]) -> PageSetup {
    let mut setup = PageSetup::default();
    let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else {
        return setup;
    };
    let mut read = |name: &str| -> Option<String> { read_docx_entry_bounded(&mut zip, name).ok() };
    if let Some(xml) = read("word/document.xml")
        && let Ok(doc) = Document::parse(&xml)
        && let Some(sect) = doc
            .descendants()
            .rev()
            .find(|n| n.is_element() && n.tag_name().name() == "sectPr")
    {
        let attr = |n: Node, k: &str| {
            n.attributes()
                .find(|a| a.name() == k)
                .and_then(|a| a.value().parse::<f32>().ok())
        };
        if let Some(sz) = sect
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "pgSz")
        {
            let (w, h) = (
                attr(sz, "w").unwrap_or(11906.0),
                attr(sz, "h").unwrap_or(16838.0),
            );
            let landscape = sz
                .attributes()
                .any(|a| a.name() == "orient" && a.value() == "landscape")
                || w > h;
            let (short, long) = (w.min(h) / 1440.0 * 25.4, w.max(h) / 1440.0 * 25.4);
            let off = |i: u8| {
                let t = PageSetup {
                    size: i,
                    ..Default::default()
                }
                .paper_mm();
                (t.0 - short).abs() + (t.1 - long).abs()
            };
            let known = 0..crate::engine::pagesetup::SIZE_NAMES.len() as u8;
            setup.size = known
                .min_by(|a, b| off(*a).total_cmp(&off(*b)))
                .unwrap_or(0);
            if off(setup.size) > 4.0 {
                setup.size = crate::engine::pagesetup::OWN_SIZE;
                setup.own_mm = (short, long);
            }
            setup.landscape = landscape;
        }
        if let Some(m) = sect
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "pgMar")
        {
            let mm = |k: &str, d: f32| attr(m, k).map(|t| t / 1440.0 * 25.4).unwrap_or(d);
            setup.margins_mm = [
                mm("top", 25.4),
                mm("right", 25.4),
                mm("bottom", 25.4),
                mm("left", 25.4),
            ];
        }
        if let Some(c) = sect
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "cols")
        {
            setup.columns = attr(c, "num").map(|n| n as u8).unwrap_or(1).clamp(1, 3);
        }
        if let Some(pb) = sect
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "pgBorders")
        {
            let top_val = pb
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "top");
            let is_dbl = top_val.is_some_and(|t| {
                t.attributes()
                    .any(|a| a.name() == "val" && a.value() == "double")
            });
            let is_thick = top_val.and_then(|t| attr(t, "sz")).unwrap_or(4.0) >= 10.0;
            setup.page_border = if is_dbl {
                3
            } else if is_thick {
                2
            } else {
                1
            };
        }
        if sect
            .children()
            .any(|c| c.is_element() && c.tag_name().name() == "lnNumType")
        {
            setup.line_numbers = true;
        }
        if sect
            .children()
            .any(|c| c.is_element() && c.tag_name().name() == "titlePg")
        {
            setup.different_first_page = true;
        }
    }
    if let Some(sxml) = read("word/settings.xml") {
        setup.different_odd_even = sxml.contains("evenAndOddHeaders");
        setup.hyphenation = sxml.contains("<w:autoHyphenation/>")
            || sxml.contains("<w:autoHyphenation w:val=\"true\"")
            || sxml.contains("<w:autoHyphenation w:val=\"1\"");
    }
    if let Some(h2) = read("word/header2.xml") {
        setup.first_header = part_text_with_fields(&h2);
    }
    if let Some(f2) = read("word/footer2.xml") {
        setup.first_footer = part_text_with_fields(&f2);
    }
    if let Some(h3) = read("word/header3.xml") {
        setup.even_header = part_text_with_fields(&h3);
    }
    if let Some(f3) = read("word/footer3.xml") {
        setup.even_footer = part_text_with_fields(&f3);
    }
    if let Some(x) = read("word/header1.xml") {
        setup.header = part_text_with_fields(&x);
    }
    if let Some(x) = read("word/footer1.xml") {
        setup.footer = part_text_with_fields(&x);
    }
    setup
}

pub fn from_docx(bytes: &[u8]) -> Result<(String, Vec<CharStyle>, FlowMeta), String> {
    let mut zip =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a .docx file: {e}"))?;
    let xml = read_docx_entry_bounded(&mut zip, "word/document.xml")?;
    let (mut text, mut attrs, meta) = parse_with(&xml, &style_names(&mut zip))?;
    // Footnote bodies come from their own part; they are appended as `[^id]: text` paragraphs.
    let notes = read_docx_entry_bounded(&mut zip, "word/footnotes.xml").unwrap_or_default();
    if let Ok(doc) = Document::parse(&notes) {
        for n in doc.descendants().filter(|n| {
            n.is_element()
                && n.tag_name().name() == "footnote"
                && !n.attributes().any(|a| a.name() == "type")
        }) {
            let Some(id) = n
                .attributes()
                .find(|a| a.name() == "id")
                .map(|a| a.value().to_owned())
            else {
                continue;
            };
            let body: String = n
                .descendants()
                .filter(|t| t.is_element() && t.tag_name().name() == "t")
                .map(|t| t.text().unwrap_or(""))
                .collect();
            let line = format!("\n[^{id}]: {}", body.trim());
            for ch in line.chars() {
                text.push(ch);
                attrs.push(CharStyle::default());
            }
        }
    }
    Ok((text, attrs, meta))
}

/// Full-fidelity `.docx` reader populating `PageSetup` and `WordDocumentData` (inline blocks,
/// per-paragraph `<w:pPr>`, structured `<w:tbl>` with `<w:gridSpan>`, page breaks, and `word/comments.xml`).
#[allow(clippy::type_complexity)]
pub fn from_docx_full(
    bytes: &[u8],
) -> Result<
    (
        String,
        Vec<CharStyle>,
        FlowMeta,
        PageSetup,
        crate::engine::wordcraft::WordDocumentData,
        crate::model::archive::NotebookAssets,
    ),
    String,
> {
    use crate::engine::wordcraft::{
        CellLook, DocBlock, DocComment, DocFormControl, DocTable, FormControlKind, ImageWrap,
        ParaProps, TabLeader, TabStop, WordDocumentData,
    };
    let (text, attrs, meta) = from_docx(bytes)?;
    let setup = page_setup_from_docx(bytes);
    let mut wd = WordDocumentData::default();
    let mut assets = crate::model::archive::NotebookAssets::default();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a zip: {e}"))?;
    let names = style_names(&mut zip);
    if let Ok(xml) = read_docx_entry_bounded(&mut zip, "docProps/core.xml")
        && let Ok(core) = Document::parse(&xml)
    {
        let text = |name: &str| {
            let of = core.descendants().find(|n| n.tag_name().name() == name);
            of.and_then(|n| n.text())
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        wd.about = crate::engine::wordcraft::About {
            author: Some(text("creator"))
                .filter(|a| a != "NoteTypeSys")
                .unwrap_or_default(),
            subject: text("subject"),
            keywords: text("keywords"),
            remarks: text("description"),
        };
    }

    // Map relationship IDs -> `word/media/*` targets for binary image extraction
    let mut rel_media: rustc_hash::FxHashMap<String, String> = rustc_hash::FxHashMap::default();
    let mut rel_charts: rustc_hash::FxHashMap<String, String> = rustc_hash::FxHashMap::default();
    if let Ok(rels_xml) = read_docx_entry_bounded(&mut zip, "word/_rels/document.xml.rels")
        && let Ok(rdoc) = Document::parse(&rels_xml)
    {
        for r in rdoc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "Relationship")
        {
            let ty = r
                .attributes()
                .find(|a| a.name() == "Type")
                .map(|a| a.value())
                .unwrap_or("");
            if let (Some(id), Some(target)) = (
                r.attributes().find(|a| a.name() == "Id").map(|a| a.value()),
                r.attributes()
                    .find(|a| a.name() == "Target")
                    .map(|a| a.value()),
            ) {
                let norm = target.trim_start_matches('/').trim_start_matches("word/");
                if ty.ends_with("/image") {
                    rel_media.insert(id.to_owned(), format!("word/{norm}"));
                } else if ty.ends_with("/chart") {
                    rel_charts.insert(id.to_owned(), format!("word/{norm}"));
                }
            }
        }
    }

    // Read word/numbering.xml if present to distinguish bullet vs numbered lists (`numId` -> is_bullet)
    let mut num_is_bullet: rustc_hash::FxHashMap<String, bool> = rustc_hash::FxHashMap::default();
    if let Ok(nxml) = read_docx_entry_bounded(&mut zip, "word/numbering.xml")
        && let Ok(ndoc) = Document::parse(&nxml)
    {
        let mut abs_bullet: rustc_hash::FxHashMap<String, bool> = rustc_hash::FxHashMap::default();
        for abs in ndoc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "abstractNum")
        {
            if let Some(aid) = abs
                .attributes()
                .find(|a| a.name() == "abstractNumId")
                .map(|a| a.value())
            {
                let is_b = abs.descendants().any(|d| {
                    d.is_element() && d.tag_name().name() == "numFmt" && w_val(d) == Some("bullet")
                });
                abs_bullet.insert(aid.to_owned(), is_b);
            }
        }
        for num in ndoc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "num")
        {
            if let Some(nid) = num
                .attributes()
                .find(|a| a.name() == "numId")
                .map(|a| a.value())
                && let Some(aid) = w(num, "abstractNumId").and_then(w_val)
            {
                num_is_bullet.insert(nid.to_owned(), abs_bullet.get(aid).copied().unwrap_or(true));
            }
        }
    }

    let mut pending_images: Vec<(u32, String, String)> = Vec::new();
    let mut pending_charts: Vec<(usize, String)> = Vec::new();
    let mut list_counters: rustc_hash::FxHashMap<String, usize> = rustc_hash::FxHashMap::default();
    let mut baseline_lines: Vec<String> = Vec::new();
    let mut saw_revision = false;

    if let Ok(xml) = read_docx_entry_bounded(&mut zip, "word/document.xml")
        && let Ok(doc) = Document::parse(&xml)
        && let Some(body) = doc
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "body")
    {
        for child in body.children().filter(|n| n.is_element()) {
            match child.tag_name().name() {
                "sdt" => {
                    let alias = child
                        .descendants()
                        .find(|d| d.is_element() && d.tag_name().name() == "alias")
                        .and_then(w_val)
                        .unwrap_or("Field")
                        .to_owned();
                    let val: String = child
                        .descendants()
                        .filter(|d| d.is_element() && d.tag_name().name() == "t")
                        .filter_map(|t| t.text())
                        .collect();
                    let id = wd.alloc_id();
                    let kind = if val.starts_with("[x]") || val.starts_with("[ ]") {
                        FormControlKind::Checkbox {
                            checked: val.starts_with("[x]"),
                        }
                    } else {
                        FormControlKind::TextField {
                            value: val.trim().to_owned(),
                            placeholder: alias.clone(),
                        }
                    };
                    wd.blocks.push(DocBlock::FormControl(DocFormControl {
                        id,
                        label: alias,
                        kind,
                    }));
                }
                "p" => {
                    // 1. Check for native OOXML `<c:chart r:id="rId..."/>`
                    if let Some(ch_node) = child
                        .descendants()
                        .find(|d| d.is_element() && d.tag_name().name() == "chart")
                        && let Some(rid) = ch_node
                            .attributes()
                            .find(|a| a.name() == "id")
                            .map(|a| a.value())
                        && let Some(zip_path) = rel_charts.get(rid)
                    {
                        let cid = wd.alloc_id();
                        let b_idx = wd.blocks.len();
                        wd.blocks.push(DocBlock::Chart(
                            crate::engine::wordcraft::DocChart::sample(cid),
                        ));
                        pending_charts.push((b_idx, zip_path.clone()));
                        continue;
                    }
                    // A text box or a shape.
                    if let Some(shape) = read_float(child) {
                        let mut shape = shape;
                        shape.id = wd.alloc_id();
                        wd.blocks.push(DocBlock::Float(shape));
                        continue;
                    }
                    // 2. Check for inline Section Break `<w:pPr><w:sectPr>`
                    if let Some(ppr) = w(child, "pPr")
                        && let Some(sp) = w(ppr, "sectPr")
                    {
                        let next_page = w(sp, "type").and_then(w_val) != Some("continuous");
                        let land = w(sp, "pgSz").map(|sz| {
                            sz.attributes()
                                .any(|a| a.name() == "orient" && a.value() == "landscape")
                        });
                        let cols = w(sp, "cols")
                            .and_then(|c| c.attributes().find(|a| a.name() == "num"))
                            .and_then(|a| a.value().parse::<u8>().ok());
                        let id = wd.alloc_id();
                        wd.blocks.push(DocBlock::SectionBreak {
                            id,
                            next_page,
                            landscape: land,
                            columns: cols,
                        });
                        continue;
                    }
                    // 3. Check for embedded binary `<a:blip r:embed="rId..."/>` image
                    if let Some(blip) = child
                        .descendants()
                        .find(|d| d.is_element() && d.tag_name().name() == "blip")
                        && let Some(rid) = blip
                            .attributes()
                            .find(|a| a.name() == "embed")
                            .map(|a| a.value())
                        && let Some(zip_path) = rel_media.get(rid)
                    {
                        let id = wd.alloc_id();
                        let ext = zip_path.rsplit('.').next().unwrap_or("png");
                        let key = format!("docx_img_{id}.{ext}");
                        let is_anchor = child
                            .descendants()
                            .any(|d| d.is_element() && d.tag_name().name() == "anchor");
                        // As wide as in Word, against a 16 cm column in its units.
                        let wide = child
                            .descendants()
                            .find(|d| d.tag_name().name() == "extent")
                            .and_then(|d| d.attribute("cx")?.parse::<f32>().ok())
                            .filter(|w| *w > 0.0);
                        let width_pct = wide.map_or(0.72, |w| (w / 5_760_000.0).clamp(0.05, 1.0));
                        pending_images.push((id, zip_path.clone(), key.clone()));
                        let alt = child
                            .descendants()
                            .find(|d| d.tag_name().name() == "docPr")
                            .and_then(|d| d.attribute("descr"))
                            .filter(|a| !a.trim().is_empty());
                        if let Some(alt) = alt {
                            wd.alts.insert(key.clone(), alt.to_owned());
                        }
                        wd.blocks.push(DocBlock::Image {
                            id,
                            asset_key: key,
                            width_pct,
                            align: 1,
                            wrap: if is_anchor {
                                ImageWrap::FloatLeft
                            } else {
                                ImageWrap::Inline
                            },
                            side_note: String::new(),
                            caption: String::new(),
                        });
                        continue;
                    }
                    // Check for native OMML `<m:oMath>` equation
                    if let Some(omath) = child
                        .descendants()
                        .find(|d| d.is_element() && d.tag_name().name() == "oMath")
                    {
                        let eq_txt: String = omath
                            .descendants()
                            .filter(|d| d.is_element() && d.tag_name().name() == "t")
                            .filter_map(|t| t.text())
                            .collect();
                        if !eq_txt.trim().is_empty() {
                            let id = wd.alloc_id();
                            wd.blocks.push(DocBlock::Equation {
                                id,
                                latex: eq_txt.trim().to_owned(),
                                caption: String::new(),
                                numbered: true,
                            });
                            continue;
                        }
                    }
                    let has_page_br = child.descendants().any(|d| {
                        d.is_element()
                            && d.tag_name().name() == "br"
                            && d.attributes()
                                .any(|a| a.name() == "type" && a.value() == "page")
                    });
                    let mut p_text = String::new();
                    let mut p_base = String::new();
                    let mut p_attrs: Vec<CharStyle> = Vec::new();
                    for node in child.children().filter(|n| n.is_element()) {
                        match node.tag_name().name() {
                            "r" => {
                                let mut c = CharStyle::default();
                                if let Some(rpr_n) = w(node, "rPr") {
                                    apply_rpr(rpr_n, &mut c);
                                }
                                for t in node.children().filter(|n| n.is_element()) {
                                    let piece = match t.tag_name().name() {
                                        "t" => t.text().unwrap_or(""),
                                        "tab" => "\t",
                                        _ => continue,
                                    };
                                    for ch in piece.chars() {
                                        p_text.push(ch);
                                        p_base.push(ch);
                                        p_attrs.push(c);
                                    }
                                }
                            }
                            "ins" => {
                                saw_revision = true;
                                for t in node
                                    .descendants()
                                    .filter(|d| d.is_element() && d.tag_name().name() == "t")
                                {
                                    for ch in t.text().unwrap_or("").chars() {
                                        p_text.push(ch);
                                        p_attrs.push(CharStyle::default());
                                    }
                                }
                            }
                            "del" => {
                                saw_revision = true;
                                for t in node
                                    .descendants()
                                    .filter(|d| d.is_element() && d.tag_name().name() == "delText")
                                {
                                    p_base.push_str(t.text().unwrap_or(""));
                                }
                            }
                            "hyperlink" => {
                                for t in node
                                    .descendants()
                                    .filter(|d| d.is_element() && d.tag_name().name() == "t")
                                {
                                    for ch in t.text().unwrap_or("").chars() {
                                        p_text.push(ch);
                                        p_base.push(ch);
                                        p_attrs.push(CharStyle::default());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if has_page_br && p_text.trim().is_empty() {
                        let id = wd.alloc_id();
                        wd.blocks.push(DocBlock::PageBreak { id });
                        continue;
                    }
                    let mut pp = ParaProps::default();
                    if let Some(ppr) = w(child, "pPr") {
                        if let Some(st) = w(ppr, "pStyle").and_then(w_val) {
                            pp.heading_level = match names.get(st).map_or(st, |n| n) {
                                "Heading1" => 1,
                                "Heading2" => 2,
                                "Heading3" => 3,
                                "Title" => 4,
                                _ => 0,
                            };
                        }
                        if let Some(jc) = w(ppr, "jc").and_then(w_val) {
                            pp.align = match jc {
                                "left" | "start" => Some(0),
                                "center" => Some(1),
                                "right" | "end" => Some(2),
                                "both" => Some(3),
                                _ => None,
                            };
                        }
                        if let Some(sp) = w(ppr, "spacing") {
                            if let Some(b) = sp
                                .attributes()
                                .find(|a| a.name() == "before")
                                .and_then(|a| a.value().parse::<f32>().ok())
                            {
                                pp.space_before_pt = (b / 20.0).clamp(0.0, 48.0);
                            }
                            if let Some(a) = sp
                                .attributes()
                                .find(|a| a.name() == "after")
                                .and_then(|a| a.value().parse::<f32>().ok())
                            {
                                pp.space_after_pt = Some((a / 20.0).clamp(0.0, 48.0));
                            }
                        }
                        if let Some(ind) = w(ppr, "ind") {
                            if let Some(l) = ind
                                .attributes()
                                .find(|a| a.name() == "left")
                                .and_then(|a| a.value().parse::<f32>().ok())
                            {
                                pp.indent_left_mm = (l / 1440.0 * 25.4).clamp(0.0, 50.0);
                            }
                            if let Some(r) = ind
                                .attributes()
                                .find(|a| a.name() == "right")
                                .and_then(|a| a.value().parse::<f32>().ok())
                            {
                                pp.indent_right_mm = (r / 1440.0 * 25.4).clamp(0.0, 50.0);
                            }
                        }
                        if let Some(tabs) = w(ppr, "tabs") {
                            for tb in tabs
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "tab")
                            {
                                let pos_mm = tb
                                    .attributes()
                                    .find(|a| a.name() == "pos")
                                    .and_then(|a| a.value().parse::<f32>().ok())
                                    .map(|t| t / 1440.0 * 25.4)
                                    .unwrap_or(140.0);
                                let align = match tb
                                    .attributes()
                                    .find(|a| a.name() == "val")
                                    .map(|a| a.value())
                                {
                                    Some("center") => 1,
                                    Some("right") => 2,
                                    _ => 0,
                                };
                                let leader = match tb
                                    .attributes()
                                    .find(|a| a.name() == "leader")
                                    .map(|a| a.value())
                                {
                                    Some("dot") => TabLeader::Dots,
                                    Some("hyphen") => TabLeader::Dashes,
                                    Some("underscore") => TabLeader::Underscore,
                                    _ => TabLeader::None,
                                };
                                pp.tab_stops.push(TabStop {
                                    pos_mm,
                                    align,
                                    leader,
                                });
                            }
                        }
                        // Import `<w:numPr>` Word bullet / numbered lists cleanly!
                        if let Some(np) = w(ppr, "numPr") {
                            let nid = w(np, "numId").and_then(w_val).unwrap_or("1").to_owned();
                            let ilvl = w(np, "ilvl")
                                .and_then(w_val)
                                .and_then(|v| v.parse::<usize>().ok())
                                .unwrap_or(0);
                            pp.indent_left_mm = pp.indent_left_mm.max((ilvl as f32) * 10.0);
                            let is_bullet = num_is_bullet.get(&nid).copied().unwrap_or(nid == "1");
                            let prefix = if is_bullet {
                                match ilvl % 3 {
                                    0 => "• ",
                                    1 => "◦ ",
                                    _ => "▪ ",
                                }
                                .to_owned()
                            } else {
                                let cnt = list_counters.entry(format!("{nid}_{ilvl}")).or_insert(0);
                                *cnt += 1;
                                format!("{cnt}. ")
                            };
                            if !p_text.starts_with(&prefix) {
                                let plen = prefix.chars().count();
                                p_text = format!("{prefix}{p_text}");
                                p_base = format!("{prefix}{p_base}");
                                let mut new_a = vec![CharStyle::default(); plen];
                                new_a.extend(p_attrs);
                                p_attrs = new_a;
                            }
                        }
                        pp.keep_with_next = w(ppr, "keepNext").is_some();
                        pp.page_break_before = w(ppr, "pageBreakBefore").is_some();
                        if let Some(bdr) = w(ppr, "pBdr") {
                            let is_bar = |n: &Node<'_, '_>| {
                                n.attributes().any(|a| {
                                    a.name() == "sz"
                                        && a.value().parse::<u32>().is_ok_and(|v| v >= 18)
                                })
                            };
                            for (bit, side) in
                                [(1u8, "top"), (2, "bottom"), (4, "left"), (8, "right")]
                            {
                                match w(bdr, side) {
                                    Some(n) if matches!(w_val(n), Some("nil" | "none")) => {}
                                    Some(n) if bit == 4 && is_bar(&n) => pp.quote_bar = true,
                                    Some(_) => pp.borders |= bit,
                                    None => {}
                                }
                            }
                        }
                        if let Some(fill) = w(ppr, "shd")
                            .and_then(|n| n.attributes().find(|a| a.name() == "fill"))
                            .map(|a| a.value())
                            && fill.len() == 6
                            && let Ok(v) = u32::from_str_radix(fill, 16)
                        {
                            pp.shade = rgb_u32([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
                        }
                    }
                    let id = wd.alloc_id();
                    let runs = crate::engine::richtext::encode_runs(&p_attrs);
                    baseline_lines.push(p_base);
                    wd.blocks.push(DocBlock::Paragraph {
                        id,
                        text: p_text,
                        runs,
                        props: pp,
                    });
                }
                "tbl" => {
                    let mut rows_out: Vec<Vec<String>> = Vec::new();
                    let mut spans_out: Vec<Vec<u8>> = Vec::new();
                    let mut vmerge_flags: Vec<Vec<u8>> = Vec::new();
                    let mut looks: Vec<(usize, usize, CellLook)> = Vec::new();
                    for tr in child
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().name() == "tr")
                    {
                        let mut r_cells = Vec::new();
                        let mut r_spans = Vec::new();
                        let mut r_vm = Vec::new();
                        for tc in tr
                            .children()
                            .filter(|n| n.is_element() && n.tag_name().name() == "tc")
                        {
                            let tc_pr = w(tc, "tcPr");
                            let span = tc_pr
                                .and_then(|p| w(p, "gridSpan"))
                                .and_then(w_val)
                                .and_then(|v| v.parse::<u8>().ok())
                                .unwrap_or(1)
                                .clamp(1, 63);
                            let vm = match tc_pr.and_then(|p| w(p, "vMerge")) {
                                Some(n) if w_val(n) == Some("restart") => 1u8,
                                Some(_) => 2u8,
                                None => 0u8,
                            };
                            let words = |p: Node| -> String {
                                p.descendants()
                                    .filter(|d| d.is_element() && d.tag_name().name() == "t")
                                    .filter_map(|t| t.text())
                                    .collect()
                            };
                            let paras = tc.descendants().filter(|d| {
                                d.has_tag_name((d.tag_name().namespace().unwrap_or(""), "p"))
                            });
                            let paras: Vec<String> = paras.map(words).collect();
                            let look = cell_look(tc, tc_pr);
                            if look != CellLook::default() {
                                looks.push((rows_out.len(), r_cells.len(), look));
                            }
                            r_cells.push(
                                paras
                                    .join(
                                        "
",
                                    )
                                    .trim_end()
                                    .to_owned(),
                            );
                            r_spans.push(span);
                            r_vm.push(vm);
                            for _ in 1..span {
                                r_cells.push(String::new());
                                r_spans.push(0);
                                r_vm.push(0);
                            }
                        }
                        if !r_cells.is_empty() {
                            rows_out.push(r_cells);
                            spans_out.push(r_spans);
                            vmerge_flags.push(r_vm);
                        }
                    }
                    if !rows_out.is_empty() {
                        let max_cols = rows_out
                            .iter()
                            .map(Vec::len)
                            .max()
                            .unwrap_or(1)
                            .clamp(1, 63);
                        for ((r, s), v) in rows_out
                            .iter_mut()
                            .zip(spans_out.iter_mut())
                            .zip(vmerge_flags.iter_mut())
                        {
                            r.resize(max_cols, String::new());
                            s.resize(max_cols, 1);
                            v.resize(max_cols, 0);
                        }
                        let nr = rows_out.len();
                        let mut row_spans = vec![vec![1u8; max_cols]; nr];
                        for c in 0..max_cols {
                            let mut r = 0usize;
                            while r < nr {
                                if vmerge_flags[r][c] == 1 {
                                    let mut span = 1usize;
                                    while r + span < nr && vmerge_flags[r + span][c] == 2 {
                                        row_spans[r + span][c] = 0;
                                        span += 1;
                                    }
                                    row_spans[r][c] = span as u8;
                                    r += span;
                                } else {
                                    r += 1;
                                }
                            }
                        }
                        let tid = wd.alloc_id();
                        let mut tbl = DocTable::new(tid, nr, max_cols);
                        tbl.rows = rows_out;
                        tbl.col_spans = spans_out;
                        tbl.row_spans = row_spans;
                        tbl.ensure_grid_invariants();
                        for (r, c, look) in looks {
                            let runs = look.runs.clone();
                            tbl.restyle((r, c), (r, c), |l| *l = look.clone());
                            if !runs.is_empty() {
                                let len = tbl.rows[r][c].chars().count();
                                let letters = crate::engine::richtext::decode_runs(&runs, len);
                                tbl.set_cell_letters(r, c, &letters);
                            }
                        }
                        wd.blocks.push(DocBlock::Table(tbl));
                    }
                }
                _ => {}
            }
        }
    }

    for (_, zip_path, key) in pending_images {
        if let Ok(entry) = zip.by_name(&zip_path) {
            let mut buf = Vec::with_capacity(entry.size().min(1024 * 1024) as usize);
            if entry.take(16 * 1024 * 1024).read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                assets.files.insert(key, buf);
            }
        }
    }
    // Parse native OOXML `word/charts/chartN.xml` into real `DocBlock::Chart`!
    for (b_idx, zip_path) in pending_charts {
        if let Ok(cxml) = read_docx_entry_bounded(&mut zip, &zip_path)
            && let Ok(cdoc) = Document::parse(&cxml)
            && let Some(DocBlock::Chart(ch)) = wd.blocks.get_mut(b_idx)
        {
            if cdoc
                .descendants()
                .any(|n| n.is_element() && n.tag_name().name() == "lineChart")
            {
                ch.kind = crate::engine::wordcraft::ChartKind::Line;
            } else if cdoc
                .descendants()
                .any(|n| n.is_element() && n.tag_name().name() == "pieChart")
            {
                ch.kind = crate::engine::wordcraft::ChartKind::Pie;
            } else {
                ch.kind = crate::engine::wordcraft::ChartKind::Bar;
            }
            let title_str: String = cdoc
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "title")
                .map(|tn| {
                    tn.descendants()
                        .filter(|d| d.is_element() && d.tag_name().name() == "t")
                        .filter_map(|t| t.text())
                        .collect()
                })
                .unwrap_or_default();
            if !title_str.trim().is_empty() {
                ch.title = title_str.trim().to_owned();
            }
            let cats: Vec<String> = cdoc
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "cat")
                .map(|cn| {
                    cn.descendants()
                        .filter(|d| d.is_element() && d.tag_name().name() == "v")
                        .filter_map(|v| v.text().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let vals: Vec<f64> = cdoc
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "val")
                .map(|vn| {
                    vn.descendants()
                        .filter(|d| d.is_element() && d.tag_name().name() == "v")
                        .filter_map(|v| v.text()?.parse::<f64>().ok())
                        .collect()
                })
                .unwrap_or_default();
            if !cats.is_empty() && !vals.is_empty() {
                ch.categories = cats;
                ch.values = vals;
            }
        }
    }

    if saw_revision {
        wd.track_changes = true;
        wd.baseline_text = Some(baseline_lines.join("\n"));
    }

    if let Ok(c_xml) = read_docx_entry_bounded(&mut zip, "word/comments.xml")
        && let Ok(doc) = Document::parse(&c_xml)
    {
        for c in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "comment")
        {
            let body: String = c
                .descendants()
                .filter(|d| d.is_element() && d.tag_name().name() == "t")
                .filter_map(|t| t.text())
                .collect();
            if body.trim().is_empty() {
                continue;
            }
            let author = c
                .attributes()
                .find(|a| a.name() == "author")
                .map(|a| a.value())
                .unwrap_or("Reviewer")
                .to_owned();
            let cid = wd.alloc_id();
            wd.comments.push(DocComment {
                id: cid,
                author,
                anchor_excerpt: String::new(),
                body: body.trim().to_owned(),
                timestamp: String::new(),
                resolved: false,
                char_offset: 0,
                block_id: 0,
            });
        }
    }

    let mut kept_bytes = 0usize;
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| {
            zip.by_index(i)
                .ok()
                .map(|e| crate::model::zip_names::text(e.name(), e.name_raw()))
        })
        .collect();
    for pname in names {
        let is_known = matches!(
            pname.as_str(),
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
        ) || pname.starts_with("word/media/")
            || pname.ends_with('/');
        if !is_known
            && kept_bytes < 4 * 1024 * 1024
            && let Ok(entry) = zip.by_name(&pname)
        {
            let mut buf = Vec::new();
            if entry.take(512 * 1024).read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                kept_bytes += buf.len();
                wd.passthrough_parts.insert(pname, buf);
            }
        }
    }

    Ok((text, attrs, meta, setup, wd, assets))
}

pub(super) fn md_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '*' | '_' | '`') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// Wrap `s` in `mark`, keeping surrounding spaces outside so Markdown still recognises it.
pub(super) fn md_wrap(s: &str, open: &str, close: &str) -> String {
    let lead = s.len() - s.trim_start().len();
    let trail = s.len() - s.trim_end().len();
    if lead + trail >= s.len() {
        return s.to_owned();
    }
    format!(
        "{}{open}{}{close}{}",
        &s[..lead],
        s.trim(),
        &s[s.len() - trail..]
    )
}

fn read_float(paragraph: Node) -> Option<crate::engine::wordcraft::Floating> {
    use crate::engine::wordcraft::{FloatShape, Floating};
    let named = |n: Node, name: &str| n.is_element() && n.tag_name().name() == name;
    let shape = paragraph.descendants().find(|n| named(*n, "wsp"))?;
    let anchor = paragraph.descendants().find(|n| named(*n, "anchor"))?;
    let find = |of: Node<'_, '_>, name: &str| of.descendants().find(|n| named(*n, name)).is_some();
    let mm = |v: Option<&str>| v.and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 36_000.0;
    let lines: Vec<String> = shape
        .descendants()
        .filter(|n| named(*n, "p"))
        .map(|p| {
            p.descendants()
                .filter(|d| named(*d, "t"))
                .filter_map(|t| t.text())
                .collect()
        })
        .collect();
    let preset = anchor
        .descendants()
        .find(|n| named(*n, "prstGeom"))
        .and_then(|n| n.attribute("prst"));
    let arrow = find(anchor, "tailEnd") || find(anchor, "headEnd");
    let named_rectangle = anchor.descendants().any(|n| {
        named(n, "docPr")
            && n.attribute("name")
                .is_some_and(|v| v.starts_with("Rectangle "))
    });
    let kind = match preset {
        Some("ellipse") => FloatShape::Ellipse,
        Some("roundRect") => FloatShape::Rounded,
        Some("line" | "straightConnector1") if arrow => FloatShape::Arrow,
        Some("line" | "straightConnector1") => FloatShape::Line,
        // Words in a rectangle make it a text box, unless it says it is a rectangle.
        _ if find(shape, "txbxContent") && !named_rectangle => FloatShape::TextBox,
        _ => FloatShape::Rectangle,
    };
    let mut out = Floating::new(0, kind);
    out.text = lines.join("\n");
    let at = |axis: &str| {
        let pos = anchor.descendants().find(|n| named(*n, axis))?;
        let off = pos.descendants().find(|n| named(*n, "posOffset"))?;
        // A place inside the margins is moved in by the usual margin.
        let inside = if pos.attribute("relativeFrom") == Some("page") {
            0.0
        } else {
            25.4
        };
        Some(mm(off.text()) + inside)
    };
    out.x_mm = at("positionH").unwrap_or(out.x_mm);
    out.y_mm = at("positionV").unwrap_or(out.y_mm);
    if let Some(size) = anchor.descendants().find(|n| named(*n, "extent")) {
        out.w_mm = mm(size.attribute("cx")).clamp(0.0, 1000.0);
        out.h_mm = mm(size.attribute("cy")).clamp(0.0, 1000.0);
    }
    out.behind = anchor.attribute("behindDoc") == Some("1");
    // Colours given by name of the theme stay as the shape has them by itself.
    if let Some(look) = shape.descendants().find(|n| named(*n, "spPr")) {
        let color = |of: Node<'_, '_>| -> Option<u32> {
            if of.children().any(|c| named(c, "noFill")) {
                return Some(0);
            }
            let solid = of.children().find(|c| named(*c, "solidFill"))?;
            let hex = solid.descendants().find_map(|n| n.attribute("val"))?;
            Some(0xFF00_0000 | u32::from_str_radix(hex, 16).ok()?)
        };
        out.fill = color(look).unwrap_or(out.fill);
        if let Some(line) = look.children().find(|c| named(*c, "ln")) {
            out.line = color(line).unwrap_or(out.line);
        }
    }
    Some(out)
}
