//! Word to text documents.

use super::body::{Body, Rels, notes_of, symbol};
use super::look::{Lists, Styles, apply_rpr, attr};
use super::*;

/// Plain text and formatting from `word/document.xml`.
pub fn parse_document(xml: &str) -> Result<(String, Vec<CharStyle>, FlowMeta), String> {
    parse_with(xml, &StyleNames::default(), &StyleNames::default())
}

/// The names of styles by their ids. Word in other languages gives its headings ids such as `1` or
/// `berschrift1`, but the names stay English in the file.
pub(super) type StyleNames = rustc_hash::FxHashMap<String, String>;

pub(super) fn names_of(root: Node) -> StyleNames {
    root.children()
        .filter(|n| n.tag_name().name() == "style")
        .filter_map(|n| {
            let id = attr(n, "styleId")?;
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

/// Cells of all tables, with the empty ones at the ends of short rows. A few bytes can ask for
/// thousands of those.
pub(super) const MAX_CELLS: usize = 10_000_000;
/// All different pictures of a document, and all its charts as XML.
const MAX_PICTURES: usize = 1 << 30;
const MAX_CHARTS: usize = 512 << 20;

fn parse_with(
    xml: &str,
    names: &StyleNames,
    ends: &StyleNames,
) -> Result<(String, Vec<CharStyle>, FlowMeta), String> {
    let doc = parse_xml(xml).map_err(|e| e.to_string())?;
    let mut text = String::new();
    let mut attrs: Vec<CharStyle> = Vec::new();
    let mut meta = FlowMeta::default();
    let mut first = true;
    let mut cells_left = MAX_CELLS;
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
            cells_left = cells_left
                .checked_sub(rows.len().saturating_mul(cols))
                .ok_or(FAR_LARGER)?;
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
                    "t" | "tab"
                        | "br"
                        | "cr"
                        | "sym"
                        | "noBreakHyphen"
                        | "footnoteReference"
                        | "endnoteReference"
                )
        }) {
            // Text inside a tracked deletion is not part of the document any more.
            if t.ancestors()
                .take_while(|a| *a != p)
                .any(|a| matches!(a.tag_name().name(), "del" | "moveFrom" | "Fallback"))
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
                "sym" => symbol(t).0.to_string(),
                "noBreakHyphen" => "\u{2011}".to_owned(),
                "endnoteReference" => attr(t, "id")
                    .and_then(|id| ends.get(id))
                    .map_or_else(String::new, |name| format!("[^{name}]")),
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
    let Ok(doc) = parse_xml(xml) else {
        return String::new();
    };
    let page = |instr: &str| {
        if instr.contains("NUMPAGES") {
            "{pages}"
        } else if instr.contains("PAGE") && !instr.contains("PAGEREF") {
            "{page}"
        } else {
            ""
        }
    };
    let mut out = String::new();
    // Whether what follows is the number Word last counted, which is not text.
    let mut counted = false;
    for n in doc.descendants().filter(|n| n.is_element()) {
        let above = |name: &str| n.ancestors().find(|a| a.tag_name().name() == name);
        match n.tag_name().name() {
            // The older form of what was read already.
            "t" | "instrText" | "fldSimple" if above("Fallback").is_some() => {}
            "p" if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            "tab" if above("r").is_some() => out.push(' '),
            "t" => {
                let field = above("fldSimple").and_then(|f| attr(f, "instr"));
                if !counted && field.is_none_or(|i| page(i).is_empty()) {
                    out.push_str(n.text().unwrap_or(""));
                }
            }
            "fldSimple" => out.push_str(page(attr(n, "instr").unwrap_or(""))),
            "instrText" => {
                let field = page(n.text().unwrap_or(""));
                out.push_str(field);
                counted |= !field.is_empty();
            }
            "fldChar" if attr(n, "fldCharType") == Some("end") => counted = false,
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
        && let Ok(doc) = parse_xml(&xml)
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
    // Word names these parts as it likes; the sections say what each is for.
    let rels = Rels::read(&read("word/_rels/document.xml.rels").unwrap_or_default());
    let mut named: Vec<(bool, String, String)> = Vec::new();
    if let Some(xml) = read("word/document.xml")
        && let Ok(doc) = parse_xml(&xml)
    {
        for n in doc.descendants().rev().filter(|n| n.is_element()) {
            let head = n.tag_name().name() == "headerReference";
            if !head && n.tag_name().name() != "footerReference" {
                continue;
            }
            let kind = attr(n, "type").unwrap_or("default").to_owned();
            let known = named.iter().any(|k| k.0 == head && k.1 == kind);
            if let Some(path) = attr(n, "id").and_then(|id| rels.parts.get(id))
                && !known
            {
                named.push((head, kind, path.clone()));
            }
        }
    }
    let guess = named.is_empty();
    let mut part = |head: bool, kind: &str, number: u8| {
        let word = if head { "header" } else { "footer" };
        let path = if guess {
            format!("word/{word}{number}.xml")
        } else {
            let found = named.iter().find(|k| k.0 == head && k.1 == kind);
            found.map(|k| k.2.clone())?
        };
        read(&path)
    };
    let text = |xml: Option<String>| xml.map_or_else(String::new, |x| part_text_with_fields(&x));
    let header = part(true, "default", 1).unwrap_or_default();
    setup.header = part_text_with_fields(&header);
    if let Ok(doc) = parse_xml(&header)
        && let Some(words) = doc
            .descendants()
            .find(|n| n.tag_name().name() == "textpath")
    {
        setup.watermark = attr(words, "string").unwrap_or("").to_owned();
    }
    setup.footer = text(part(false, "default", 1));
    setup.first_header = text(part(true, "first", 2));
    setup.first_footer = text(part(false, "first", 2));
    setup.even_header = text(part(true, "even", 3));
    setup.even_footer = text(part(false, "even", 3));
    setup
}

pub fn from_docx(bytes: &[u8]) -> Result<(String, Vec<CharStyle>, FlowMeta), String> {
    let mut zip =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a .docx file: {e}"))?;
    let xml = read_docx_entry_bounded(&mut zip, "word/document.xml")?;
    let styles = read_docx_entry_bounded(&mut zip, "word/styles.xml").unwrap_or_default();
    let names =
        parse_xml(&styles).map_or_else(|_| StyleNames::default(), |d| names_of(d.root_element()));
    let feet = read_docx_entry_bounded(&mut zip, "word/footnotes.xml").unwrap_or_default();
    let ends = read_docx_entry_bounded(&mut zip, "word/endnotes.xml").unwrap_or_default();
    let (feet, ends) = (parse_xml(&feet).ok(), parse_xml(&ends).ok());
    let notes =
        |doc: &'_ Option<roxmltree::Document<'_>>, end: bool| -> Vec<(String, String, String)> {
            let words = |n: Node| -> String {
                let text = n
                    .descendants()
                    .filter(|t| t.is_element() && t.tag_name().name() == "t");
                text.map(|t| t.text().unwrap_or("")).collect()
            };
            let all = doc.as_ref().map(|d| notes_of(d, end)).unwrap_or_default();
            (all.into_iter())
                .map(|(id, name, n)| (id, name, words(n)))
                .collect()
        };
    let (feet, ends) = (notes(&feet, false), notes(&ends, true));
    let end_names = ends.iter().map(|n| (n.0.clone(), n.1.clone())).collect();
    let (mut text, mut attrs, meta) = parse_with(&xml, &names, &end_names)?;
    // The notes come from parts of their own; they are appended as `[^id]: text` paragraphs.
    for (_, name, body) in feet.iter().chain(&ends) {
        let line = format!("\n[^{name}]: {}", body.trim());
        attrs.extend(line.chars().map(|_| CharStyle::default()));
        text.push_str(&line);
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
    use crate::engine::wordcraft::{CommentReply, DocBlock, DocComment};
    let (text, attrs, mut meta) = from_docx(bytes)?;
    let mut setup = page_setup_from_docx(bytes);
    let mut assets = crate::model::archive::NotebookAssets::default();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a zip: {e}"))?;
    let mut part = |name: &str| read_docx_entry_bounded(&mut zip, name).unwrap_or_default();
    let (xml, styles_xml) = (part("word/document.xml"), part("word/styles.xml"));
    let (feet, ends) = (part("word/footnotes.xml"), part("word/endnotes.xml"));
    let doc = parse_xml(&xml)?;
    let styles_doc = parse_xml(&styles_xml).ok();
    let (feet, ends) = (parse_xml(&feet).ok(), parse_xml(&ends).ok());
    let styles = Styles::new(styles_doc.as_ref(), &part("word/theme/theme1.xml"));
    let lists = Lists::read(&part("word/numbering.xml"));
    let rels = Rels::read(&part("word/_rels/document.xml.rels"));
    let mut body = Body::new(&styles, lists, rels);
    let (paper, m) = (setup.paper_mm(), setup.safe_margins_mm());
    body.room_mm = (paper.0 - m[1] - m[3]).max(10.0);
    let mut all_notes = Vec::new();
    for (doc, end) in [(&feet, false), (&ends, true)] {
        for (id, name, n) in doc.as_ref().map(|d| notes_of(d, end)).unwrap_or_default() {
            body.notes.insert((end, id), name.clone());
            all_notes.push((end, name, n));
        }
    }
    let root = doc.root_element();
    let named = |n: &Node| n.is_element() && n.tag_name().name() == "body";
    body.read(doc.descendants().find(named).unwrap_or(root))?;
    // Each part has its own links.
    let mut of =
        |name: &str| Rels::read(&read_docx_entry_bounded(&mut zip, name).unwrap_or_default());
    body.rels = of("word/_rels/footnotes.xml.rels");
    let mut ends_rels = Some(of("word/_rels/endnotes.xml.rels"));
    let mut at_ends = false;
    for (end, name, n) in all_notes {
        if end != at_ends {
            at_ends = end;
            body.rels = ends_rels.take().unwrap_or_default();
        }
        body.add_note(&name, n);
    }
    body.finish(&mut meta, &mut setup);
    let Body {
        mut wd,
        images: pending_images,
        chart_parts,
        anchors,
        ..
    } = body;
    if let Ok(xml) = read_docx_entry_bounded(&mut zip, "docProps/core.xml")
        && let Ok(core) = parse_xml(&xml)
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

    // A picture that is shown several times is read and kept once.
    let mut pictures: rustc_hash::FxHashMap<String, std::sync::Arc<Vec<u8>>> =
        rustc_hash::FxHashMap::default();
    let mut left = MAX_PICTURES;
    for (_, zip_path, key) in pending_images {
        if let Some(picture) = pictures.get(&zip_path) {
            assets.files.insert_arc(key, picture.clone());
        } else if let Ok(entry) = zip.by_name(&zip_path) {
            let mut buf = Vec::with_capacity(entry.size().min(1024 * 1024) as usize);
            if entry.take(16 * 1024 * 1024).read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                left = left.checked_sub(buf.len()).ok_or(FAR_LARGER)?;
                let picture = std::sync::Arc::new(buf);
                assets.files.insert_arc(key, picture.clone());
                pictures.insert(zip_path, picture);
            }
        }
    }
    // Parse native OOXML `word/charts/chartN.xml` into real `DocBlock::Chart`!
    let mut left = MAX_CHARTS;
    let places: rustc_hash::FxHashMap<u32, usize> = if chart_parts.is_empty() {
        Default::default()
    } else {
        let all = wd.blocks.iter().enumerate();
        all.map(|(i, b)| (b.id(), i)).collect()
    };
    for (id, zip_path) in chart_parts {
        let Some(&b_idx) = places.get(&id) else {
            continue;
        };
        let Ok(cxml) = read_docx_entry_bounded(&mut zip, &zip_path) else {
            continue;
        };
        // One large chart can be named again and again.
        left = left.checked_sub(cxml.len()).ok_or(FAR_LARGER)?;
        if let Ok(cdoc) = parse_xml(&cxml)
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

    if let Ok(c_xml) = read_docx_entry_bounded(&mut zip, "word/comments.xml")
        && let Ok(doc) = parse_xml(&c_xml)
    {
        let more = read_docx_entry_bounded(&mut zip, "word/commentsExtended.xml");
        let more = more.unwrap_or_default();
        let more = parse_xml(&more).ok();
        let done: rustc_hash::FxHashSet<&str> = (more.iter())
            .flat_map(|d| d.descendants())
            .filter(|n| matches!(attr(*n, "done"), Some("1" | "true")))
            .filter_map(|n| attr(n, "paraId"))
            .collect();
        let above: rustc_hash::FxHashMap<&str, &str> = (more.iter())
            .flat_map(|d| d.descendants())
            .filter_map(|n| Some((attr(n, "paraId")?, attr(n, "paraIdParent")?)))
            .collect();
        let mut threads: rustc_hash::FxHashMap<&str, usize> = Default::default();
        // Where the blocks begin in the text of the whole document.
        let mut starts = rustc_hash::FxHashMap::default();
        let (mut flat, mut looks, mut at) = (String::new(), Vec::new(), 0);
        for b in &wd.blocks {
            starts.insert(b.id(), at);
            flat.clear();
            looks.clear();
            b.flatten_into(&mut flat, &mut looks);
            at += looks.len() + 1;
        }
        for c in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "comment")
        {
            let named = |d: &Node, name: &str| d.is_element() && d.tag_name().name() == name;
            let mut paragraphs = c.descendants().filter(|d| named(d, "p"));
            let words = |p: Node| -> String {
                let text = p.descendants().filter(|d| named(d, "t"));
                text.filter_map(|t| t.text()).collect()
            };
            let body = paragraphs.clone().map(words).collect::<Vec<_>>().join("\n");
            if body.trim().is_empty() {
                continue;
            }
            let last = paragraphs.next_back().and_then(|p| attr(p, "paraId"));
            let anchor = attr(c, "id").and_then(|id| anchors.get(id));
            let (block_id, at, anchor_excerpt) = anchor.cloned().unwrap_or_default();
            // `2026-05-01T10:30:00Z`
            let date = attr(c, "date").and_then(|d| d.get(..16));
            let date = date.unwrap_or_default().replace('T', " ");
            let author = attr(c, "author").unwrap_or("Reviewer").to_owned();
            // Answers stand with what they answer, also those to another answer.
            let up = last.and_then(|p| above.get(p));
            if let Some(at) = up.and_then(|p| threads.get(p).copied()) {
                threads.extend(last.map(|p| (p, at)));
                wd.comments[at].replies.push(CommentReply {
                    author,
                    body: body.trim().to_owned(),
                    timestamp: date,
                });
                continue;
            }
            threads.extend(last.map(|p| (p, wd.comments.len())));
            let cid = wd.alloc_id();
            wd.comments.push(DocComment {
                id: cid,
                author,
                replies: Vec::new(),
                anchor_excerpt,
                body: body.trim().to_owned(),
                timestamp: date,
                resolved: last.is_some_and(|p| done.contains(p)),
                char_offset: starts.get(&block_id).map_or(0, |s| s + at),
                block_id,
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
                | "word/endnotes.xml"
                | "word/settings.xml"
        ) || pname.starts_with("word/media/")
            || pname.starts_with("word/charts/")
            || pname.starts_with("word/header")
            || pname.starts_with("word/footer")
            || pname.starts_with("word/comments")
            || pname.ends_with(".rels")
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

pub(super) fn read_float(anchor: Node, shape: Node) -> crate::engine::wordcraft::Floating {
    use crate::engine::wordcraft::{FloatShape, Floating};
    let named = |n: Node, name: &str| n.is_element() && n.tag_name().name() == name;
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
    out
}
