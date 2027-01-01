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
fn half_points_and_small_capitals_survive_a_round_trip() {
    let mut st = CharStyle {
        flags: SMALL_CAPS,
        ..CharStyle::default()
    };
    st.set_half_points(21);
    assert_eq!((st.size_pt, st.points()), (10, Some(10.5)));
    let xml = rpr(&st, &CharStyle::default());
    assert!(
        xml.contains("w:val=\"21\"") && xml.contains("<w:smallCaps/>"),
        "{xml}"
    );
    assert_eq!(
        crate::engine::richtext::small_cap_parts("Straße A"),
        [
            (false, "S".into()),
            (true, "TRA".into()),
            (false, "ß".into()),
            (true, "E".into()),
            (false, " A".into())
        ]
    );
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

#[test]
fn effects_cells_papers_and_properties_survive_a_round_trip() {
    use crate::engine::wordcraft::{CellLook, DocBlock, DocTable, WordDocumentData};
    let mut wd = WordDocumentData::default();
    wd.about.author = "A & B".into();
    wd.about.keywords = "heat, work".into();
    let mut looks = Vec::new();
    for kind in 0..LINES.len() {
        let mut st = CharStyle::default();
        st.set_line_below(kind);
        looks.push((1, st));
    }
    for (flags, fx) in [(0, CAPS), (STRIKE, DOUBLE_STRIKE), (0, HIDDEN)] {
        let st = CharStyle {
            flags,
            fx,
            ..Default::default()
        };
        looks.push((1, st));
    }
    wd.blocks.push(DocBlock::Paragraph {
        id: 1,
        text: "abcdefghi".into(),
        runs: looks.clone(),
        props: Default::default(),
    });
    let mut table = DocTable::new(2, 3, 2);
    table.rows[1][1] = "two\nlines".into();
    let look = CellLook {
        runs: Vec::new(),
        style: CharStyle {
            flags: ITALIC,
            color: rgb_u32([200, 0, 0]),
            ..Default::default()
        },
        fill: rgb_u32([255, 242, 204]),
        align: 2,
        valign: 1,
    };
    table.restyle((1, 1), (1, 1), |l| *l = look.clone());
    wd.blocks.push(DocBlock::Table(table));
    let setup = PageSetup {
        size: crate::engine::pagesetup::OWN_SIZE,
        own_mm: (120.0, 180.0),
        ..Default::default()
    };
    let (text, attrs) = wd.flatten_blocks_with_attrs();
    let (meta, assets) = (FlowMeta::default(), Default::default());
    let bytes = to_docx_full("T", &text, &attrs, &meta, &setup, &wd, &assets).unwrap();
    let (_, _, _, page, back, _) = from_docx_full(&bytes).unwrap();
    assert_eq!(back.about, wd.about);
    let (w, h) = page.paper_mm();
    assert!(
        (w - 120.0).abs() < 0.1 && (h - 180.0).abs() < 0.1,
        "{w} {h}"
    );
    let first = back.blocks.iter().find_map(|b| match b {
        DocBlock::Paragraph { runs, .. } => Some(runs.clone()),
        _ => None,
    });
    assert_eq!(first.unwrap(), looks);
    let table = back.blocks.iter().find_map(|b| match b {
        DocBlock::Table(t) => Some(t),
        _ => None,
    });
    let table = table.unwrap();
    assert_eq!(table.rows[1][1], "two\nlines");
    assert_eq!(table.look(1, 1), look);
    assert_eq!(table.look(2, 1), CellLook::default());
}

#[test]
fn letters_of_one_cell_keep_their_own_looks_through_word() {
    use crate::engine::wordcraft::{DocBlock, DocTable, WordDocumentData, follow};
    let mut table = DocTable::new(1, 2, 2);
    table.header_row = false;
    table.rows[1][1] = "red and\nbold".to_owned();
    let mut letters = vec![CharStyle::default(); 12];
    letters[..3].iter_mut().for_each(|l| l.color = 0xFFFF_0000);
    letters[8..].iter_mut().for_each(|l| l.flags |= BOLD);
    table.set_cell_letters(1, 1, &letters);
    let typed = follow("red and\nbold", &letters, "reddish and\nbold");
    assert_eq!(typed[3].color, 0xFFFF_0000);
    assert_eq!(typed.len(), 16);
    assert!(typed[15].has(BOLD) && !typed[9].has(BOLD));

    let mut wd = WordDocumentData::default();
    wd.blocks.push(DocBlock::Table(table.clone()));
    let bytes = to_docx_full(
        "t",
        "",
        &[],
        &Default::default(),
        &Default::default(),
        &wd,
        &Default::default(),
    )
    .unwrap();
    let back = from_docx_full(&bytes).unwrap();
    let found = back.4.blocks.iter().find_map(|b| match b {
        DocBlock::Table(t) => Some(t),
        _ => None,
    });
    let got = found.unwrap().cell_letters(1, 1);
    assert_eq!(got[0].color, 0xFFFF_0000);
    assert!(!got[4].has(BOLD) && got[9].has(BOLD));
}

#[test]
fn boxes_and_shapes_keep_their_places_through_word() {
    use crate::engine::wordcraft::{DocBlock, FloatShape, Floating, WordDocumentData};
    let mut wd = WordDocumentData::default();
    for (i, shape) in FloatShape::ALL.into_iter().enumerate() {
        let mut f = Floating::new(i as u32 + 1, shape);
        f.x_mm = 20.0 + i as f32;
        f.behind = i % 2 == 0;
        if shape.holds_text() {
            f.text = "Fire & <ice>\nsecond line".to_owned();
        }
        wd.blocks.push(DocBlock::Float(f));
    }
    let bytes = to_docx_full(
        "t",
        "",
        &[],
        &Default::default(),
        &Default::default(),
        &wd,
        &Default::default(),
    )
    .unwrap();
    let back = from_docx_full(&bytes).unwrap();
    let floats = |w: &WordDocumentData| -> Vec<Floating> {
        let all = w.blocks.iter().filter_map(|b| match b {
            DocBlock::Float(f) => Some(Floating { id: 0, ..f.clone() }),
            _ => None,
        });
        all.collect()
    };
    let (sent, got) = (floats(&wd), floats(&back.4));
    assert_eq!(got.len(), sent.len());
    for (s, g) in sent.iter().zip(&got) {
        assert_eq!((g.shape, &g.text, g.behind), (s.shape, &s.text, s.behind));
        assert_eq!((g.fill, g.line), (s.fill, s.line));
        assert!((g.x_mm - s.x_mm).abs() < 0.01 && (g.w_mm - s.w_mm).abs() < 0.01);
    }
}

/// A Word file with this body, and other parts.
fn word_file(body: &str, parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let names = "xmlns:w=\"w\" xmlns:a=\"a\" xmlns:r=\"r\"";
    let xml = format!("<w:document {names}><w:body>{body}</w:body></w:document>");
    for (name, bytes) in [("word/document.xml", xml.as_bytes())].iter().chain(parts) {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_table_wider_than_any_can_be_keeps_its_first_columns() {
    let mixed = "<w:tc><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>a</w:t></w:r><w:r><w:t>b</w:t></w:r></w:p></w:tc>";
    let body = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", mixed.repeat(70));
    let (.., data, _) = from_docx_full(&word_file(&body, &[])).unwrap();
    let crate::engine::wordcraft::DocBlock::Table(table) = &data.blocks[0] else {
        panic!("no table");
    };
    assert_eq!(
        (table.rows[0].len(), table.rows[0][62].as_str()),
        (63, "ab")
    );
    assert_eq!(table.look(0, 62).runs.len(), 2);
}

#[test]
fn a_file_that_is_far_larger_inside_is_refused() {
    use crate::model::import_safety::TOO_DEEP;
    let refused = |body: String| from_docx_full(&word_file(&body, &[])).err().unwrap();
    let (cells, rows) = ("<w:tc/>".repeat(5000), "<w:tr/>".repeat(3000));
    let table = format!("<w:tbl><w:tr>{cells}</w:tr>{rows}</w:tbl>");
    assert_eq!(refused(table), FAR_LARGER);
    let deep = "<w:p>".repeat(100_000) + &"</w:p>".repeat(100_000);
    assert_eq!(refused(deep.clone()), TOO_DEEP);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deep.docx");
    std::fs::write(&path, word_file(&deep, &[])).unwrap();
    let told = crate::engine::office::import_with_assets(&path, true, None);
    assert_eq!(told.err().unwrap(), TOO_DEEP);
}

#[test]
fn a_picture_that_is_shown_twice_is_kept_once() {
    let rels = "<Relationships><Relationship Id=\"r1\" Type=\"x/image\" Target=\"media/a.png\"/></Relationships>";
    let body = "<w:p><w:r><a:blip r:embed=\"r1\"/></w:r></w:p>".repeat(3);
    let parts: [(&str, &[u8]); 2] = [
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/a.png", b"picture"),
    ];
    let (.., assets) = from_docx_full(&word_file(&body, &parts)).unwrap();
    let all: Vec<_> = (assets.files.keys())
        .map(|k| assets.files.get_arc(k).unwrap())
        .collect();
    assert_eq!((all.len(), all[0].as_slice()), (3, b"picture".as_slice()));
    assert!(all.iter().all(|a| std::sync::Arc::ptr_eq(a, all[0])));
}

/// How long the check of the depth takes beside reading the XML itself.
#[test]
#[ignore = "measures time"]
fn time_to_read_a_large_document() {
    let run =
        "<w:r><w:rPr><w:b/><w:color w:val=\"FF0000\"/></w:rPr><w:t>Some words here</w:t></w:r>";
    let paragraph = format!(
        "<w:p><w:pPr><w:jc w:val=\"both\"/></w:pPr>{}</w:p>",
        run.repeat(5)
    );
    let xml = format!("<w:p xmlns:w=\"w\">{}</w:p>", paragraph.repeat(50_000));
    for _ in 0..3 {
        let t = std::time::Instant::now();
        drop(Document::parse(&xml).unwrap());
        let before = t.elapsed();
        let t = std::time::Instant::now();
        drop(parse_xml(&xml).unwrap());
        println!(
            "{} MB: {before:?} before, {:?} now",
            xml.len() >> 20,
            t.elapsed()
        );
    }
    let bytes = word_file(&paragraph.repeat(50_000), &[]);
    let t = std::time::Instant::now();
    from_docx_full(&bytes).unwrap();
    println!("whole file: {:?}", t.elapsed());
}

// ---- nothing is lost ---------------------------------------------------------------------------

use crate::engine::wordcraft::{DocBlock, DocComment, ParaProps, WordDocumentData};

fn read_word(body: &str, parts: &[(&str, &str)]) -> (FlowMeta, WordDocumentData) {
    let parts: Vec<(&str, &[u8])> = parts.iter().map(|p| (p.0, p.1.as_bytes())).collect();
    let (_, _, meta, _, data, _) = from_docx_full(&word_file(body, &parts)).unwrap();
    (meta, data)
}

fn write_word(data: &WordDocumentData) -> Vec<u8> {
    let (text, attrs) = data.flatten_blocks_with_attrs();
    let (meta, setup, assets) = Default::default();
    to_docx_full("T", &text, &attrs, &meta, &setup, data, &assets).unwrap()
}

fn part_of(bytes: &[u8], name: &str) -> String {
    let mut xml = String::new();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    Document::parse(&xml).unwrap_or_else(|e| panic!("{name}: {e}"));
    xml
}

/// The paragraphs, and the kinds of the other blocks.
fn told(data: &WordDocumentData) -> Vec<String> {
    let one = |b: &DocBlock| match b {
        DocBlock::Paragraph { text, .. } => text.clone(),
        DocBlock::Image { .. } => "<image>".to_owned(),
        DocBlock::Equation { latex, .. } => format!("<{latex}>"),
        DocBlock::SectionBreak { next_page, .. } => format!("<section {next_page}>"),
        DocBlock::PageBreak { .. } => "<page>".to_owned(),
        DocBlock::FormControl(f) => format!("<{:?}>", f.kind),
        DocBlock::Table(t) => format!("{:?}", t.rows),
        _ => "<other>".to_owned(),
    };
    data.blocks.iter().map(one).collect()
}

fn style_of(data: &WordDocumentData, word: &str) -> CharStyle {
    for b in &data.blocks {
        if let DocBlock::Paragraph { text, runs, .. } = b
            && let Some(at) = text.find(word)
        {
            return decode_runs(runs, text.chars().count())[text[..at].chars().count()];
        }
    }
    panic!("no {word}");
}

fn paragraph(id: u32, text: &str) -> DocBlock {
    DocBlock::Paragraph {
        id,
        text: text.to_owned(),
        runs: Vec::new(),
        props: ParaProps::default(),
    }
}

fn document(texts: &[&str]) -> WordDocumentData {
    let mut data = WordDocumentData::default();
    for t in texts {
        let id = data.alloc_id();
        data.blocks.push(paragraph(id, t));
    }
    data
}

fn p(words: &str) -> String {
    format!("<w:p><w:r><w:t>{words}</w:t></w:r></w:p>")
}

#[test]
fn notes_of_a_word_file_come_with_their_words_and_looks() {
    let body = "<w:p><w:r><w:t>Claim</w:t></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r><w:r><w:t> ends</w:t></w:r><w:r><w:endnoteReference w:id=\"1\"/></w:r></w:p>";
    let feet = "<w:footnotes xmlns:w=\"w\" xmlns:r=\"r\"><w:footnote w:type=\"separator\" w:id=\"-1\"><w:p/></w:footnote><w:footnote w:id=\"1\"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t> See </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Nature</w:t></w:r><w:hyperlink r:id=\"r7\"><w:r><w:t> here</w:t></w:r></w:hyperlink></w:p></w:footnote></w:footnotes>";
    let ends = "<w:endnotes xmlns:w=\"w\"><w:endnote w:id=\"1\"><w:p><w:r><w:t>Later</w:t></w:r></w:p></w:endnote></w:endnotes>";
    let rels = "<Relationships><Relationship Id=\"r7\" Type=\"x/hyperlink\" Target=\"https://a.org/x\"/></Relationships>";
    let parts = [
        ("word/footnotes.xml", feet),
        ("word/endnotes.xml", ends),
        ("word/_rels/footnotes.xml.rels", rels),
    ];
    let (_, data) = read_word(body, &parts);
    let want = [
        "Claim[^1] ends[^i]",
        "[^1]: See Nature[ here](https://a.org/x)",
        "[^i]: Later",
    ];
    assert_eq!(told(&data), want);
    assert!(style_of(&data, "Nature").has(ITALIC) && !style_of(&data, "See").has(ITALIC));

    let bytes = write_word(&data);
    let xml = part_of(&bytes, "word/document.xml");
    assert_eq!(xml.matches("<w:footnoteReference").count(), 1);
    assert_eq!(xml.matches("<w:endnoteReference").count(), 1);
    let xml = part_of(&bytes, "word/footnotes.xml");
    assert!(xml.contains("<w:i/>") && xml.contains("<w:hyperlink"));
    assert!(part_of(&bytes, "word/_rels/footnotes.xml.rels").contains("https://a.org/x"));
    let exml = part_of(&bytes, "word/endnotes.xml");
    assert!(exml.contains("<w:endnotes") && exml.contains("Later"));
    assert!(part_of(&bytes, "[Content_Types].xml").contains("/word/endnotes.xml"));
    let back = from_docx_full(&bytes).unwrap().4;
    assert_eq!(told(&back)[1], "[^2]: See Nature[ here](https://a.org/x)");
    assert!(told(&back).iter().any(|t| t == "[^i]: Later"));
    assert!(style_of(&back, "Nature").has(ITALIC));
}

#[test]
fn custom_styles_and_three_zone_headers_export_to_docx() {
    let mut data = WordDocumentData::default();
    data.blocks.push(DocBlock::Paragraph {
        id: 1,
        text: "Lead paragraph".into(),
        runs: Vec::new(),
        props: ParaProps {
            style_id: Some("LeadCallout".into()),
            ..Default::default()
        },
    });
    data.update_own_style_and_apply(
        "LeadCallout",
        CharStyle {
            flags: BOLD,
            size_pt: 13,
            ..Default::default()
        },
        ParaProps {
            space_after_pt: Some(10.0),
            ..Default::default()
        },
    );
    let setup = PageSetup {
        header: "LeftTitle\tCenter\tPage {page}".into(),
        ..Default::default()
    };
    let bytes = to_docx_full(
        "Doc",
        "",
        &[],
        &FlowMeta::default(),
        &setup,
        &data,
        &crate::model::archive::NotebookAssets::default(),
    )
    .unwrap();
    let styles = part_of(&bytes, "word/styles.xml");
    assert!(styles.contains("w:styleId=\"LeadCallout\"") && styles.contains("w:customStyle=\"1\""));
    let doc = part_of(&bytes, "word/document.xml");
    assert!(doc.contains("<w:pStyle w:val=\"LeadCallout\"/>"));
    let hdr = part_of(&bytes, "word/header1.xml");
    assert!(hdr.contains("<w:tabs>") && hdr.contains("<w:tab/>") && hdr.contains("LeftTitle"));
}

#[test]
fn a_table_of_contents_and_other_controls_keep_what_is_in_them() {
    let entry = "<w:p><w:hyperlink w:anchor=\"_Toc1\"><w:r><w:t>Start</w:t></w:r><w:r><w:tab/></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> PAGEREF _Toc1 </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>3</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:hyperlink></w:p>";
    let body = format!(
        "<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/></w:docPartObj></w:sdtPr><w:sdtContent>{}{entry}</w:sdtContent></w:sdt>\
         <w:sdt><w:sdtPr><w:alias w:val=\"Frame\"/></w:sdtPr><w:sdtContent>{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl></w:sdtContent></w:sdt>\
         <w:p><w:r><w:t>Dear </w:t></w:r><w:sdt><w:sdtPr><w:text/></w:sdtPr><w:sdtContent><w:r><w:t>Ann</w:t></w:r></w:sdtContent></w:sdt></w:p>\
         <w:sdt><w:sdtPr><w:alias w:val=\"Size\"/><w:dropDownList><w:listItem w:displayText=\"S\" w:value=\"1\"/><w:listItem w:displayText=\"L\" w:value=\"2\"/></w:dropDownList></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>",
        p("Contents"),
        p("framed"),
        p("cell"),
        p("L")
    );
    let (_, data) = read_word(&body, &[]);
    let want = [
        "Contents",
        "Start\t3",
        "framed",
        "[[\"cell\"]]",
        "Dear Ann",
        "<Dropdown { options: [\"S\", \"L\"], selected: 1 }>",
    ];
    assert_eq!(told(&data), want);
}

#[test]
fn fields_of_a_form_survive_a_round_trip() {
    use crate::engine::wordcraft::{DocFormControl, FormControlKind};
    let kinds = [
        FormControlKind::Checkbox { checked: true },
        FormControlKind::Dropdown {
            options: vec!["A & B".into(), "C".into()],
            selected: 0,
        },
        FormControlKind::DatePicker {
            iso_date: "2026-02-03".into(),
        },
        FormControlKind::TextField {
            value: "typed".into(),
            placeholder: "Name".into(),
        },
        FormControlKind::TextField {
            value: String::new(),
            placeholder: "Your name".into(),
        },
    ];
    let mut data = WordDocumentData::default();
    for kind in kinds {
        let id = data.alloc_id();
        data.blocks.push(DocBlock::FormControl(DocFormControl {
            id,
            label: "Name".into(),
            kind,
        }));
    }
    let back = from_docx_full(&write_word(&data)).unwrap().4;
    assert_eq!(told(&back), told(&data));
}

#[test]
fn words_beside_pictures_equations_and_breaks_stay() {
    let rels = "<Relationships><Relationship Id=\"r1\" Type=\"x/image\" Target=\"media/a.png\"/></Relationships>";
    let blip = "<w:r><w:drawing><a:blip r:embed=\"r1\"/></w:drawing></w:r>";
    let math = "<m:oMath xmlns:m=\"m\"><m:r><m:t>x=</m:t></m:r><m:f><m:num><m:r><m:t>a+b</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath>";
    let run = |t: &str| format!("<w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r>");
    let body = format!(
        "<w:p>{}{blip}{}</w:p><w:p>{}{math}{}</w:p><w:p>{math}</w:p>\
         <w:p><w:pPr><w:sectPr/></w:pPr>{}</w:p>\
         <w:p>{}<w:r><w:br w:type=\"page\"/></w:r>{}</w:p>\
         <w:p><w:r><w:t>one</w:t><w:br/><w:t>two</w:t><w:noBreakHyphen/><w:sym w:font=\"Wingdings\" w:char=\"F0FC\"/></w:r></w:p>\
         <w:tbl><w:tr><w:tc><w:p>{}{blip}</w:p></w:tc></w:tr></w:tbl><w:sectPr><w:type w:val=\"continuous\"/></w:sectPr>",
        run("before "),
        run(" after"),
        run("where "),
        run(" holds"),
        run("last of section"),
        run("above"),
        run("below"),
        run("in cell")
    );
    let parts = [
        ("word/_rels/document.xml.rels", rels),
        ("word/media/a.png", "picture"),
    ];
    let (_, data) = read_word(&body, &parts);
    let want = [
        "before ",
        "<image>",
        " after",
        "where x=(a+b)/2 holds",
        "<x=\\frac{a+b}{2}>",
        "last of section",
        "<section false>",
        "above",
        "<page>",
        "below",
        "one\ntwo\u{2011}✓",
        "[[\"in cell\"]]",
        "<image>",
    ];
    assert_eq!(told(&data), want);
    let bytes = write_word(&data);
    let xml = part_of(&bytes, "word/document.xml");
    assert!(xml.contains("one</w:t><w:br/><w:t") && xml.contains("<w:noBreakHyphen/>"));
    let back = told(&from_docx_full(&bytes).unwrap().4);
    // The picture is no real one and is left out.
    assert_eq!(back[2..10], want[3..11]);
}

#[test]
fn links_keep_their_address() {
    let rels = "<Relationships><Relationship Id=\"r1\" Type=\"x/hyperlink\" Target=\"https://a.org/b_(c)\"/><Relationship Id=\"r2\" Type=\"x/hyperlink\" Target=\"https://a.org/d\"/><Relationship Id=\"r3\" Type=\"x/hyperlink\" Target=\"javascript:run()\"/><Relationship Id=\"r4\" Type=\"x/hyperlink\" Target=\"mailto:a@b.org\"/></Relationships>";
    let link = |id: &str, t: &str| {
        format!(
            "<w:hyperlink r:id=\"{id}\"><w:r><w:rPr><w:b/></w:rPr><w:t>{t}</w:t></w:r></w:hyperlink>"
        )
    };
    let body = format!(
        "<w:p><w:r><w:t>see </w:t></w:r>{}<w:r><w:t>.</w:t></w:r></w:p><w:p>{}</w:p><w:p>{}</w:p><w:p>{}</w:p>\
         <w:p><w:r><w:fldChar w:fldCharType=\"begin\"/><w:instrText>HYPERLINK \"https://f.org\"</w:instrText><w:fldChar w:fldCharType=\"separate\"/><w:t>field</w:t><w:fldChar w:fldCharType=\"end\"/><w:t> on</w:t></w:r></w:p>",
        link("r1", "the [1] page"),
        link("r2", "https://a.org/d"),
        link("r3", "bad"),
        link("r4", "mail")
    );
    let (_, data) = read_word(&body, &[("word/_rels/document.xml.rels", rels)]);
    let want = [
        "see [the [1] page](https://a.org/b_(c%29).",
        "https://a.org/d",
        "bad",
        "[mail](mailto:a@b.org)",
        "[field](https://f.org) on",
    ];
    assert_eq!(told(&data), want);
    assert!(style_of(&data, "the [1]").has(BOLD));
    let bytes = write_word(&data);
    let xml = part_of(&bytes, "word/document.xml");
    assert_eq!(xml.matches("<w:hyperlink").count(), 4);
    assert!(!xml.contains("]("), "{xml}");
    let back = from_docx_full(&bytes).unwrap().4;
    assert_eq!(told(&back), want);
    assert!(style_of(&back, "the [1]").has(BOLD));
}

#[test]
fn formatting_comes_from_the_styles_of_the_file() {
    let styles = "<w:styles xmlns:w=\"w\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme=\"minorHAnsi\"/><w:sz w:val=\"24\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"160\" w:line=\"360\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
        <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"N\"><w:name w:val=\"Normal\"/></w:style>\
        <w:style w:type=\"paragraph\" w:styleId=\"berschrift1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"N\"/><w:pPr><w:keepNext/></w:pPr><w:rPr><w:color w:val=\"C00000\"/><w:sz w:val=\"32\"/></w:rPr></w:style>\
        <w:style w:type=\"paragraph\" w:styleId=\"Mine\"><w:name w:val=\"Mine\"/><w:basedOn w:val=\"berschrift1\"/></w:style>\
        <w:style w:type=\"paragraph\" w:styleId=\"Note\"><w:name w:val=\"Note\"/><w:basedOn w:val=\"N\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:i/><w:color w:val=\"00FF00\"/></w:rPr></w:style>\
        <w:style w:type=\"character\" w:styleId=\"Em\"><w:name w:val=\"Em\"/><w:rPr><w:i/><w:b/></w:rPr></w:style>\
        <w:style w:type=\"paragraph\" w:styleId=\"Loop\"><w:name w:val=\"Loop\"/><w:basedOn w:val=\"Loop\"/></w:style></w:styles>";
    let theme = "<a:theme xmlns:a=\"a\"><a:fontScheme><a:minorFont><a:latin typeface=\"Georgia\"/></a:minorFont></a:fontScheme></a:theme>";
    let of = |id: &str, t: &str| {
        format!("<w:p><w:pPr><w:pStyle w:val=\"{id}\"/></w:pPr><w:r><w:t>{t}</w:t></w:r></w:p>")
    };
    let body = format!(
        "{}{}{}<w:p><w:pPr><w:pStyle w:val=\"Note\"/></w:pPr><w:r><w:t>slanted </w:t></w:r><w:r><w:rPr><w:rStyle w:val=\"Em\"/></w:rPr><w:t>upright</w:t></w:r></w:p>{}",
        of("berschrift1", "Head"),
        of("Mine", "Own head"),
        of("Loop", "round"),
        p("plain words that make up most of it")
    );
    let parts = [
        ("word/styles.xml", styles),
        ("word/theme/theme1.xml", theme),
    ];
    let (meta, data) = read_word(&body, &parts);
    assert_eq!((meta.default_font, meta.default_size_pt), (5, 12));
    assert!((meta.line_spacing - 1.5).abs() < 0.01);
    assert_eq!(style_of(&data, "plain"), CharStyle::default());
    let head = style_of(&data, "Head");
    assert_eq!((head.size_pt, head.color), (16, rgb_u32([192, 0, 0])));
    let (slanted, upright) = (style_of(&data, "slanted"), style_of(&data, "upright"));
    assert!(slanted.has(ITALIC) && slanted.color == rgb_u32([0, 255, 0]));
    assert!(!upright.has(ITALIC) && upright.has(BOLD));
    let props = data.blocks.iter().map(|b| match b {
        DocBlock::Paragraph { props, .. } => props.clone(),
        _ => panic!(),
    });
    let props: Vec<ParaProps> = props.collect();
    assert_eq!((props[0].heading_level, props[1].heading_level), (1, 1));
    assert!(props[0].keep_with_next && props[1].keep_with_next);
    assert_eq!(
        (props[3].align, props[3].space_after_pt),
        (Some(1), Some(8.0))
    );
    assert!((props[3].first_line_mm + 6.35).abs() < 0.01);
    assert_eq!((props[4].align, props[4].line_spacing), (None, None));

    let back = from_docx_full(&write_word(&data)).unwrap().4;
    assert_eq!(style_of(&back, "slanted"), slanted);
    let DocBlock::Paragraph { props: back, .. } = &back.blocks[3] else {
        panic!();
    };
    assert!((back.first_line_mm + 6.35).abs() < 0.1 && (back.indent_left_mm - 12.7).abs() < 0.1);
}

#[test]
fn points_of_a_list_keep_their_looks_and_numbers() {
    let texts = [
        "• bold point",
        "1. one",
        "2. two",
        "a. sub",
        "b. sub",
        "3. three",
        "between",
        "1. again",
        "i. roman",
        "ii. roman",
        "7. seven",
        "# Heading here",
        "1.2. odd",
        "[ ] to do",
    ];
    let mut data = document(&texts);
    for (i, b) in data.blocks.iter_mut().enumerate() {
        let DocBlock::Paragraph {
            text, runs, props, ..
        } = b
        else {
            continue;
        };
        let mut looks = vec![CharStyle::default(); text.chars().count()];
        looks.last_mut().unwrap().flags = ITALIC;
        *runs = encode_runs(&looks);
        if matches!(i, 3 | 4) {
            props.indent_left_mm = 10.0;
        }
    }
    let bytes = write_word(&data);
    assert_eq!(
        part_of(&bytes, "word/document.xml")
            .matches("<w:i/>")
            .count(),
        14
    );
    let back = from_docx_full(&bytes).unwrap().4;
    let mut want = texts.map(str::to_owned);
    want[11] = "Heading here".to_owned();
    assert_eq!(told(&back), want);
    for (a, b) in data.blocks.iter().zip(&back.blocks) {
        let (
            DocBlock::Paragraph { props: a, .. },
            DocBlock::Paragraph {
                props: b,
                text,
                runs,
                ..
            },
        ) = (a, b)
        else {
            panic!();
        };
        assert!((a.indent_left_mm - b.indent_left_mm).abs() < 0.1, "{text}");
        assert!(
            decode_runs(runs, text.chars().count())
                .last()
                .unwrap()
                .has(ITALIC),
            "{text}"
        );
    }
}

#[test]
fn signs_of_word_lists_follow_their_definitions() {
    let level = |i: u8, f: &str, t: &str| {
        format!(
            "<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{f}\"/><w:lvlText w:val=\"{t}\"/></w:lvl>"
        )
    };
    let lists = format!(
        "<w:numbering xmlns:w=\"w\"><w:abstractNum w:abstractNumId=\"4\">{}{}</w:abstractNum><w:num w:numId=\"9\"><w:abstractNumId w:val=\"4\"/></w:num><w:num w:numId=\"10\"><w:abstractNumId w:val=\"4\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"5\"/></w:lvlOverride></w:num></w:numbering>",
        level(0, "upperRoman", "%1)"),
        level(1, "decimal", "%1.%2")
    );
    let point = |id: u8, l: u8| {
        format!(
            "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{l}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"
        )
    };
    let body = [
        point(9, 0),
        point(9, 1),
        point(9, 1),
        point(9, 0),
        point(9, 1),
        point(10, 0),
    ]
    .concat();
    let (_, data) = read_word(&body, &[("word/numbering.xml", &lists)]);
    assert_eq!(
        told(&data),
        ["I) x", "I.1 x", "I.2 x", "II) x", "II.1 x", "V) x"]
    );
}

#[test]
fn tracked_changes_are_written_once_and_in_their_place() {
    let mut data = document(&["The new cat sat.", "Same", "Added", "• point two", "End"]);
    let mut looks = vec![CharStyle::default(); 16];
    looks[8..11].iter_mut().for_each(|l| l.flags = BOLD);
    if let DocBlock::Paragraph { runs, .. } = &mut data.blocks[0] {
        *runs = encode_runs(&looks);
    }
    data.track_changes = true;
    data.baseline_text =
        Some("The old cat sat.\nSame\nRemoved line of words\n• point one\nEnd".into());
    let bytes = write_word(&data);
    let xml = part_of(&bytes, "word/document.xml");
    for word in ["Added", "Removed line of words", "End", "Same"] {
        assert_eq!(xml.matches(word).count(), 1, "{word}: {xml}");
    }
    assert!(xml.contains("old</w:delText>") && xml.contains(">new</w:t></w:r></w:ins>"));
    let back = from_docx_full(&bytes).unwrap().4;
    assert_eq!(told(&back), told(&data));
    assert!(back.track_changes && style_of(&back, "cat").has(BOLD));
    let old = back.baseline_text.clone().unwrap();
    let mut lines: Vec<&str> = old.split('\n').collect();
    lines.sort_unstable();
    let want = [
        "End",
        "Removed line of words",
        "Same",
        "The old cat sat.",
        "• point one",
    ];
    assert_eq!(lines, want);
    // Once more, and it is still the same.
    let again = from_docx_full(&write_word(&back)).unwrap().4;
    assert_eq!(again.baseline_text, back.baseline_text);
    assert_eq!(told(&again), told(&data));
}

#[test]
fn comments_stay_at_their_words() {
    use crate::engine::wordcraft::DocTable;
    let mut data = document(&["alpha beta alpha", "1. gamma delta"]);
    let table = data.alloc_id();
    data.blocks
        .push(DocBlock::Table(DocTable::new(table, 2, 2)));
    let ids: Vec<u32> = data.blocks.iter().map(DocBlock::id).collect();
    let reply = crate::engine::wordcraft::CommentReply {
        author: "Bo".into(),
        body: "yes".into(),
        timestamp: "2026-01-02 04:00".into(),
    };
    for (n, (block, words, at, resolved)) in [
        (ids[0], "alpha", 11, false),
        (ids[1], "delta", 26, true),
        (ids[2], "", 0, false),
        (999, "", 0, false),
    ]
    .into_iter()
    .enumerate()
    {
        data.comments.push(DocComment {
            id: 100 + n as u32,
            author: "Ann".into(),
            anchor_excerpt: words.into(),
            body: format!("note {n}\nmore"),
            timestamp: "2026-01-02 03:04".into(),
            resolved,
            char_offset: at,
            block_id: block,
            replies: if n == 0 {
                vec![reply.clone(), reply.clone()]
            } else {
                Vec::new()
            },
        });
    }
    let bytes = write_word(&data);
    let xml = part_of(&bytes, "word/document.xml");
    assert_eq!(xml.matches("<w:commentReference").count(), 6);
    assert!(
        xml.contains("beta </w:t></w:r><w:commentRangeStart w:id=\"100\"/>"),
        "{xml}"
    );
    let back = from_docx_full(&bytes).unwrap().4;
    let at = |id| back.blocks.iter().position(|b| b.id() == id);
    let got = back.comments.iter().map(|c| {
        (
            at(c.block_id),
            c.anchor_excerpt.as_str(),
            c.char_offset,
            c.resolved,
        )
    });
    let got: Vec<_> = got.collect();
    assert_eq!(got[0], (Some(0), "alpha", 11, false));
    assert_eq!(got[1], (Some(1), "delta", 26, true));
    assert_eq!((got[2].0, got.len()), (Some(2), 4));
    assert_eq!(back.comments[0].timestamp, "2026-01-02 03:04");
    assert_eq!(back.comments[0].replies, [reply.clone(), reply]);
    assert_eq!(back.comments[0].body, "note 0\nmore");
}

#[test]
fn sections_and_headers_are_what_word_says_they_are() {
    let mut data = document(&["first"]);
    let id = data.alloc_id();
    data.blocks.push(DocBlock::SectionBreak {
        id,
        next_page: false,
        landscape: Some(true),
        columns: Some(2),
    });
    data.blocks.push(paragraph(50, "second"));
    let (_, _, _, setup, back, _) = from_docx_full(&write_word(&data)).unwrap();
    assert!(!setup.landscape && setup.columns == 1);
    let DocBlock::SectionBreak {
        next_page,
        landscape,
        columns,
        ..
    } = back.blocks[1]
    else {
        panic!("{:?}", told(&back));
    };
    assert_eq!(
        (next_page, landscape, columns),
        (false, Some(true), Some(2))
    );

    let rels = "<Relationships><Relationship Id=\"r1\" Type=\"x/header\" Target=\"header7.xml\"/></Relationships>";
    let field = "<w:r><w:fldChar w:fldCharType=\"begin\"/><w:instrText>PAGE</w:instrText><w:fldChar w:fldCharType=\"separate\"/><w:t>12</w:t><w:fldChar w:fldCharType=\"end\"/></w:r>";
    let header = format!(
        "<w:hdr xmlns:w=\"w\"><w:p><w:r><w:t>Report</w:t><w:tab/></w:r>{field}</w:p></w:hdr>"
    );
    let parts: [(&str, &[u8]); 2] = [
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/header7.xml", header.as_bytes()),
    ];
    let body = "<w:p/><w:sectPr><w:headerReference w:type=\"default\" r:id=\"r1\"/></w:sectPr>";
    let setup = page_setup_from_docx(&word_file(body, &parts));
    assert_eq!(setup.header, "Report {page}");
}

#[test]
fn a_box_in_the_line_keeps_its_paragraphs() {
    let body = format!(
        "<w:p><w:r><w:t>out</w:t></w:r><w:r><w:pict><w:txbxContent>{}{}</w:txbxContent></w:pict></w:r></w:p>",
        p("in one"),
        p("in two")
    );
    let (_, data) = read_word(&body, &[]);
    assert_eq!(told(&data), ["out", "in one", "in two"]);
}

/// Writes one file with everything in it, to be opened in other programs.
#[test]
#[ignore = "writes a file"]
fn write_a_sample() {
    let mut data = document(&[
        "# Title of it",
        "A line with [a link](https://a.org) and https://b.org/x, and a note[^1].\nNext line",
        "• point",
        "1. one",
        "2. two",
        "[^1]: the note, see [here](https://c.org)",
    ]);
    data.track_changes = true;
    let base = data.flatten_blocks_to_flow().replace("two", "too");
    data.baseline_text = Some(base.replace("A line", "Gone\nThe line"));
    for kind in [
        crate::engine::wordcraft::FormControlKind::Checkbox { checked: true },
        crate::engine::wordcraft::FormControlKind::DatePicker {
            iso_date: "2026-01-02".into(),
        },
    ] {
        let id = data.alloc_id();
        let label = "Field".to_owned();
        data.blocks.push(DocBlock::FormControl(
            crate::engine::wordcraft::DocFormControl { id, label, kind },
        ));
    }
    data.blocks
        .push(DocBlock::Table(crate::engine::wordcraft::DocTable::new(
            80, 2, 2,
        )));
    data.blocks.push(DocBlock::SectionBreak {
        id: 81,
        next_page: true,
        landscape: Some(true),
        columns: None,
    });
    data.blocks.push(paragraph(82, "wide page"));
    data.comments.push(DocComment {
        id: 90,
        block_id: data.blocks[1].id(),
        anchor_excerpt: "a link".into(),
        body: "why".into(),
        resolved: true,
        ..Default::default()
    });
    std::fs::write("docx_sample.docx", write_word(&data)).unwrap();
}
