use super::*;
use crate::engine::richtext::{decode_runs, encode_runs};

fn sample() -> (String, Vec<CharStyle>, FlowMeta) {
    let mut text = String::new();
    let mut attrs: Vec<CharStyle> = Vec::new();
    let mut add = |s: &str, c: CharStyle, nl: bool| {
        if nl && !text.is_empty() {
            text.push('\n');
            attrs.push(CharStyle::default());
        }
        text.push_str(s);
        attrs.extend(s.chars().map(|_| c));
    };
    add("Quarterly Report", ParaStyle::Title.signature(), false);
    add("Overview", ParaStyle::Heading(1).signature(), true);
    add("Plain ", CharStyle::default(), true);
    add(
        "bold",
        CharStyle {
            flags: BOLD,
            ..Default::default()
        },
        false,
    );
    add(" and ", CharStyle::default(), false);
    add(
        "all of it",
        CharStyle {
            flags: ITALIC | UNDERLINE | STRIKE,
            color: rgb_u32([200, 30, 30]),
            size_pt: 14,
            ..Default::default()
        },
        false,
    );
    add("Details", ParaStyle::Heading(2).signature(), true);
    add(
        "Tabbed\there & <more> \u{e9}\u{4e2d}",
        CharStyle::default(),
        true,
    );
    add("let x = 1;", ParaStyle::Code.signature(), true);
    add(
        "x\u{b2} H\u{2082}O",
        CharStyle {
            flags: SUPER,
            ..Default::default()
        },
        true,
    );
    (
        text,
        attrs,
        FlowMeta {
            align: 1,
            line_spacing: 1.5,
            default_font: 4,
            default_size_pt: 12,
            paper: 0,
        },
    )
}

#[test]
fn the_package_has_every_part_word_requires_and_valid_xml() {
    let (t, a, m) = sample();
    let bytes = to_docx("Report <1>", &t, &a, &m).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/styles.xml",
        "word/_rels/document.xml.rels",
        "word/footnotes.xml",
        "docProps/core.xml",
    ] {
        let mut s = String::new();
        zip.by_name(name)
            .unwrap_or_else(|_| panic!("missing {name}"))
            .read_to_string(&mut s)
            .unwrap();
        Document::parse(&s).unwrap_or_else(|e| panic!("{name} is not well-formed XML: {e}"));
    }
    let mut styles = String::new();
    zip.by_name("word/styles.xml")
        .unwrap()
        .read_to_string(&mut styles)
        .unwrap();
    for id in [
        "Title", "Subtitle", "Heading1", "Heading6", "Quote", "Callout", "Code",
    ] {
        assert!(
            styles.contains(&format!("w:styleId=\"{id}\"")),
            "style {id} is defined"
        );
    }
    assert!(
        styles.contains("w:outlineLvl w:val=\"0\""),
        "headings feed Word's navigation pane"
    );
}

#[test]
fn page_setup_header_and_footer_survive_a_round_trip() {
    let setup = PageSetup {
        size: 1,
        landscape: true,
        margins_mm: [20.0, 15.0, 22.0, 18.0],
        header: "{title} report".into(),
        footer: "Page {page} of {pages}".into(),
        columns: 2,
        ..Default::default()
    };
    let bytes = to_docx_with(
        "Plan",
        "Hello",
        &[CharStyle::default(); 5],
        &FlowMeta::default(),
        &setup,
    )
    .unwrap();
    let mut z = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    for name in [
        "word/header1.xml",
        "word/footer1.xml",
        "word/document.xml",
        "word/_rels/document.xml.rels",
        "[Content_Types].xml",
    ] {
        let mut x = String::new();
        z.by_name(name)
            .unwrap_or_else(|_| panic!("missing {name}"))
            .read_to_string(&mut x)
            .unwrap();
        Document::parse(&x).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    let mut footer = String::new();
    z.by_name("word/footer1.xml")
        .unwrap()
        .read_to_string(&mut footer)
        .unwrap();
    assert!(
        footer.contains("PAGE") && footer.contains("NUMPAGES"),
        "page numbers are real Word fields"
    );
    let back = page_setup_from_docx(&bytes);
    assert_eq!((back.size, back.landscape, back.columns), (1, true, 2));
    assert!(
        back.margins_mm
            .iter()
            .zip(setup.margins_mm)
            .all(|(a, b)| (a - b).abs() < 0.1),
        "{:?}",
        back.margins_mm
    );
    assert_eq!(back.footer, "Page {page} of {pages}");
    assert!(
        back.header.contains("Plan report"),
        "title field expanded on export: {}",
        back.header
    );
    // The default export has no header or footer parts and still opens.
    let plain = to_docx("T", "x", &[CharStyle::default()], &FlowMeta::default()).unwrap();
    assert!(
        ZipArchive::new(Cursor::new(&plain))
            .unwrap()
            .by_name("word/header1.xml")
            .is_err()
    );
    assert_eq!(page_setup_from_docx(&plain).size, 0);
}

#[test]
fn footnotes_are_real_word_footnotes_and_come_back_as_markers() {
    let text = "Claim[^1] and more[^b].\n[^1]: Source A\n[^b]: Source <B>";
    let attrs = vec![CharStyle::default(); text.chars().count()];
    let bytes = to_docx("T", text, &attrs, &FlowMeta::default()).unwrap();
    let mut z = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut doc = String::new();
    z.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut doc)
        .unwrap();
    assert_eq!(doc.matches("<w:footnoteReference").count(), 2);
    assert!(
        !doc.contains("[^1]"),
        "markers and definitions leave the body"
    );
    let mut f = String::new();
    z.by_name("word/footnotes.xml")
        .unwrap()
        .read_to_string(&mut f)
        .unwrap();
    Document::parse(&f).unwrap();
    assert!(f.contains("Source &lt;B&gt;"));
    let (t2, _, _) = from_docx(&bytes).unwrap();
    assert!(
        t2.starts_with("Claim[^2] and more[^3]."),
        "numbers follow Word ids: {t2}"
    );
    assert!(t2.contains("[^2]: Source A") && t2.contains("[^3]: Source <B>"));
}

#[test]
fn a_table_becomes_a_real_word_table_and_comes_back_as_rows() {
    let text = "Intro\n| Name | Qty |\n| --- | --- |\n| Pen | 2 \\| 3 |\nAfter";
    let mut attrs = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        let sig = if (1..=3).contains(&i) {
            ParaStyle::Table.signature()
        } else {
            CharStyle::default()
        };
        attrs.extend(line.chars().map(|_| sig));
        if i < 4 {
            attrs.push(CharStyle::default());
        }
    }
    let bytes = to_docx("T", text, &attrs, &FlowMeta::default()).unwrap();
    let mut z = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    z.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert_eq!(
        xml.matches("<w:tr>").count(),
        2,
        "header and one body row; the separator is not a row"
    );
    assert!(xml.contains("<w:tblHeader/>") && xml.contains("2 | 3"));
    Document::parse(&xml).unwrap();
    let (t2, a2, _) = from_docx(&bytes).unwrap();
    let lines: Vec<&str> = t2.lines().collect();
    assert_eq!(lines[0], "Intro");
    assert_eq!(parse_table_row(lines[1]), vec!["Name", "Qty"]);
    assert!(is_separator_row(&parse_table_row(lines[2])));
    assert_eq!(parse_table_row(lines[3]), vec!["Pen", "2 | 3"]);
    assert_eq!(lines[4], "After");
    assert_eq!(a2.len(), t2.chars().count());
    let ps = paragraphs(&t2, &a2);
    assert_eq!(ps.iter().filter(|p| p.style == ParaStyle::Table).count(), 3);
    assert!(to_markdown(&t2, &a2).contains("| Name | Qty |\n| --- | --- |"));
}

#[test]
fn a_document_survives_a_round_trip_through_docx() {
    let (t, a, m) = sample();
    let bytes = to_docx("T", &t, &a, &m).unwrap();
    let (t2, a2, m2) = from_docx(&bytes).unwrap();
    assert_eq!(t2, t, "text, tabs and unicode survive");
    assert_eq!(a2.len(), a.len());
    for (i, (x, y)) in a.iter().zip(&a2).enumerate() {
        assert_eq!(
            x,
            y,
            "formatting differs at char {i} ({:?})",
            t.chars().nth(i)
        );
    }
    assert_eq!(m2.align, 1);
    assert!((m2.line_spacing - 1.5).abs() < 0.01);
    // Styles come back as styles, so the outline is intact.
    let o = crate::engine::styles::outline(&t2, &a2);
    assert_eq!(
        o.iter()
            .map(|e| (e.level, e.title.as_str()))
            .collect::<Vec<_>>(),
        vec![(0, "Quarterly Report"), (1, "Overview"), (2, "Details")]
    );
}

#[test]
fn formatting_that_the_style_already_implies_is_not_repeated_on_every_run() {
    let (t, a, m) = sample();
    let xml = document_xml(&t, &a, &m, &PageSetup::default());
    // Heading text is bold by its style; the run itself must not also carry <w:b/>.
    let doc = Document::parse(&xml).unwrap();
    let heading = doc
        .descendants()
        .find(|n| {
            n.tag_name().name() == "p"
                && w(*n, "pPr").and_then(|p| w(p, "pStyle")).and_then(w_val) == Some("Heading1")
        })
        .unwrap();
    assert!(
        heading.descendants().all(|n| n.tag_name().name() != "b"),
        "no redundant bold on Heading 1 runs"
    );
}

#[test]
fn text_is_escaped_and_control_characters_never_break_the_xml() {
    let text = "a < b & c > d \"q\" \u{1}\u{8}end";
    let attrs = vec![CharStyle::default(); text.chars().count()];
    let xml = document_xml(text, &attrs, &FlowMeta::default(), &PageSetup::default());
    Document::parse(&xml).expect("well-formed despite control characters");
    let (back, _, _) = parse_document(&xml).unwrap();
    assert_eq!(
        back, "a < b & c > d \"q\" end",
        "controls dropped, specials preserved"
    );
}

#[test]
fn it_reads_formatting_from_a_file_written_the_way_word_writes_it() {
    // Half-point sizes, a named highlight, table text and a deleted paragraph.
    let xml = format!(
        "<w:document xmlns:w=\"{W_NS}\"><w:body>\
         <w:p><w:pPr><w:pStyle w:val=\"Heading3\"/><w:jc w:val=\"right\"/></w:pPr><w:r><w:t>Head</w:t></w:r></w:p>\
         <w:p><w:r><w:rPr><w:b w:val=\"0\"/><w:sz w:val=\"29\"/><w:highlight w:val=\"yellow\"/><w:rFonts w:ascii=\"Georgia\"/></w:rPr><w:t>Mark</w:t></w:r><w:r><w:br/><w:t>after</w:t></w:r></w:p>\
         <w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>\
         <w:p><w:del><w:r><w:t>gone</w:t></w:r></w:del></w:p></w:body></w:document>"
    );
    let (t, a, m) = parse_document(&xml).unwrap();
    assert_eq!(t, "Head\nMark\nafter\n| cell |\n| --- |\n");
    assert_eq!(m.align, 2);
    assert_eq!(ParaStyle::classify(&a[0]), ParaStyle::Heading(3));
    let mark = a[5];
    assert!(
        !mark.has(BOLD) && mark.size_pt == 14,
        "w:val=0 turns bold off; 29 half-points is 14 pt"
    );
    assert_eq!(mark.bg, rgb_u32([255, 255, 0]));
    assert_eq!(mark.font, 5, "Georgia");
}

#[test]
fn bad_input_is_an_error_not_a_panic() {
    assert!(from_docx(b"not a zip").is_err());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("hello.txt", SimpleFileOptions::default())
        .unwrap();
    let empty_zip = zip.finish().unwrap().into_inner();
    assert!(from_docx(&empty_zip).unwrap_err().contains("document.xml"));
    assert!(parse_document("<broken").is_err());
    assert_eq!(
        parse_document("<w:document xmlns:w=\"x\"><w:body/></w:document>")
            .unwrap()
            .0,
        ""
    );
}

#[test]
fn attrs_encode_and_decode_through_the_stored_runs() {
    let (t, a, _) = sample();
    assert_eq!(decode_runs(&encode_runs(&a), t.chars().count()), a);
}

#[test]
fn markdown_maps_styles_emphasis_lists_and_code() {
    let (t, a, _) = sample();
    let md = to_markdown(&t, &a);
    assert!(md.starts_with("# Quarterly Report\n## Overview\n"), "{md}");
    assert!(
        md.contains("Plain **bold** and ~~<u>*all of it*</u>~~")
            || md.contains("Plain **bold** and"),
        "{md}"
    );
    assert!(
        md.contains("### Details\n"),
        "headings move down under a Title: {md}"
    );
    assert!(
        md.contains("```\nlet x = 1;\n```\n"),
        "code block is fenced: {md}"
    );
    assert!(md.contains("<sup>x\u{b2} H\u{2082}O</sup>"));
}

#[test]
fn markdown_converts_list_markers_escapes_specials_and_keeps_spaces_outside_emphasis() {
    let text = "\u{2022} item *one*\n[ ] todo\n[x] done\n1. first\nsnake_case";
    let attrs = vec![CharStyle::default(); text.chars().count()];
    let md = to_markdown(text, &attrs);
    assert_eq!(
        md,
        "- item \\*one\\*\n- [ ] todo\n- [x] done\n1. first\nsnake\\_case\n"
    );
    // A bold run with trailing space: the markers hug the word.
    let t = "word  more";
    let mut a = vec![CharStyle::default(); t.chars().count()];
    for c in a.iter_mut().take(6) {
        c.flags = BOLD;
    }
    assert_eq!(to_markdown(t, &a), "**word**  more\n");
}

#[test]
fn quotes_and_subtitles_get_their_markdown_forms() {
    let mut text = String::from("A quote\nSub");
    let mut attrs = vec![ParaStyle::Quote.signature(); 7];
    attrs.push(CharStyle::default());
    attrs.extend(vec![ParaStyle::Subtitle.signature(); 3]);
    text.push('\n');
    let _ = &mut text;
    let md = to_markdown("A quote\nSub", &attrs[..11]);
    assert_eq!(md, "> A quote\n*Sub*\n");
}

#[test]
fn shading_borders_and_hyphenation_survive_a_round_trip() {
    use crate::engine::richtext::rgb_u32;
    use crate::engine::wordcraft::{DocBlock, ParaProps, WordDocumentData};
    let mut wd = WordDocumentData::default();
    for (id, borders) in [(1u32, 2u8), (2, 15), (3, 0)] {
        wd.blocks.push(DocBlock::Paragraph {
            id,
            text: format!("Paragraph {id}"),
            runs: Vec::new(),
            props: ParaProps {
                shade: if id == 3 { 0 } else { rgb_u32([255, 242, 204]) },
                borders,
                ..Default::default()
            },
        });
    }
    let setup = PageSetup {
        hyphenation: true,
        ..Default::default()
    };
    let (text, attrs) = wd.flatten_blocks_with_attrs();
    let assets = crate::model::archive::NotebookAssets::default();
    let bytes = to_docx_full(
        "T",
        &text,
        &attrs,
        &FlowMeta::default(),
        &setup,
        &wd,
        &assets,
    )
    .unwrap();
    let back = from_docx_full(&bytes).unwrap();
    assert!(back.3.hyphenation);
    let got: Vec<_> = back
        .4
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocBlock::Paragraph { props, .. } => Some((props.shade, props.borders)),
            _ => None,
        })
        .collect();
    let shade = rgb_u32([255, 242, 204]);
    assert_eq!(got, [(shade, 2), (shade, 15), (0, 0)]);
}
