use super::*;
use crate::engine::pdf_text::extract_spans;
use hayro::hayro_syntax::Pdf;

const LONG: &str = "Heat flows from the warmer body to the colder one until both have the same \
temperature. How fast it does so depends on the difference, on the area between them and on what \
they are made of. ";

fn para(text: &str, props: ParaProps) -> DocBlock {
    DocBlock::Paragraph {
        id: 1,
        text: text.to_owned(),
        runs: Vec::new(),
        props,
    }
}

fn level(n: u8) -> ParaProps {
    ParaProps {
        heading_level: n,
        ..Default::default()
    }
}

fn pdf(blocks: Vec<DocBlock>, setup: &PageSetup, align: u8, assets: &NotebookAssets) -> Vec<u8> {
    let words = WordDocumentData {
        blocks,
        ..Default::default()
    };
    let meta = FlowMeta {
        align,
        default_font: 1,
        ..Default::default()
    };
    let out = export_text_document_pdf("Prüfung", "", &meta, setup, &words, assets);
    if let Ok(dir) = std::env::var("NOTESYS_LOOK") {
        let name = std::thread::current()
            .name()
            .unwrap_or("x")
            .replace("::", "_");
        std::fs::write(format!("{dir}/{name}.pdf"), &out).unwrap();
    }
    out
}

/// The text of every page, words in reading order.
fn read(bytes: &[u8]) -> Vec<String> {
    let pdf = Pdf::new(bytes.to_vec()).unwrap();
    (0..pdf.pages().len())
        .map(|i| {
            let spans = extract_spans(&pdf, i, (210.0, 297.0));
            let words: Vec<_> = spans.iter().map(|s| s.text.as_str()).collect();
            words.join(" ")
        })
        .collect()
}

#[test]
fn every_letter_can_be_read_again() {
    let mut runs = vec![(3, CharStyle::default())];
    runs.push((
        5,
        CharStyle {
            flags: BOLD | ITALIC | UNDERLINE,
            color: 0xffb0_2020,
            ..Default::default()
        },
    ));
    let mixed = DocBlock::Paragraph {
        id: 2,
        text: "In bold and slanted, 5 m² of Αθήνα and Москва, café „Zürich“ – 3 €".into(),
        runs,
        props: ParaProps::default(),
    };
    let blocks = vec![
        para("Wärmelehre", level(1)),
        para(&LONG.repeat(3), ParaProps::default()),
        mixed,
        para(
            "See https://example.org/a_page. for more",
            ParaProps::default(),
        ),
    ];
    let out = pdf(blocks, &PageSetup::default(), 3, &NotebookAssets::default());
    let pages = read(&out);
    assert_eq!(pages.len(), 1);
    for words in [
        "Wärmelehre",
        "Αθήνα",
        "Москва",
        "café",
        "„Zürich“",
        "3 €",
        "5 m²",
    ] {
        assert!(pages[0].contains(words), "{words} in {}", pages[0]);
    }
    let doc = Document::load_mem(&out).unwrap();
    let text = String::from_utf8_lossy(&out);
    assert!(
        text.contains("https://example.org/a_page)"),
        "the link leads there"
    );
    assert!(doc.catalog().unwrap().has(b"Outlines"));
    // Only the letters used are in the file, not the whole font of 400 kB.
    assert!(out.len() < 90_000, "{} bytes", out.len());
}

#[test]
fn justified_lines_end_at_the_margin() {
    let long = LONG.repeat(6);
    let out = pdf(
        vec![para(&long, ParaProps::default())],
        &PageSetup::default(),
        3,
        &NotebookAssets::default(),
    );
    let pdf = Pdf::new(out).unwrap();
    let spans = extract_spans(&pdf, 0, (210.0, 297.0));
    let mut lines: BTreeMap<i32, f32> = BTreeMap::new();
    for s in &spans {
        let end = lines.entry(s.y_mm.round() as i32).or_default();
        *end = end.max(s.x_mm + s.width_mm);
    }
    assert!(lines.len() > 8);
    let ends: Vec<f32> = lines.into_values().collect();
    for end in &ends[..ends.len() - 1] {
        assert!((end - 184.6).abs() < 1.0, "{ends:?}");
    }
}

#[test]
fn nothing_is_lost_over_pages_tables_and_notes() {
    let mut blocks = vec![
        para("Report", level(4)),
        para(&format!("First[^1] {LONG}"), ParaProps::default()),
        para("[^1]: The note at the foot.", ParaProps::default()),
    ];
    for i in 0..14 {
        blocks.push(para(&format!("Part {i}"), level(2)));
        blocks.push(para(&LONG.repeat(3), ParaProps::default()));
    }
    let mut table = DocTable::new(9, 1, 3);
    table.rows = vec![vec![String::new(); 3]; 60];
    table.caption = "All measurements".into();
    table.header_row = true;
    for (r, row) in table.rows.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = match (r, c) {
                (0, _) => format!("Head{c}"),
                (_, 2) => format!("cell{r}x{c} with a text that needs more than a line to be read"),
                _ => format!("cell{r}x{c}"),
            };
        }
    }
    blocks.push(DocBlock::Table(table));
    blocks.push(DocBlock::Equation {
        id: 7,
        latex: r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}".into(),
        caption: "Roots".into(),
        numbered: true,
    });
    for kind in ChartKind::ALL {
        let chart = DocChart {
            kind,
            ..DocChart::sample(3)
        };
        blocks.push(DocBlock::Chart(chart));
    }
    for kind in SmartArtKind::ALL {
        let art = DocSmartArt {
            kind,
            ..DocSmartArt::sample(4)
        };
        blocks.push(DocBlock::SmartArt(art));
    }
    for style in WordArtStyle::ALL {
        let art = DocWordArt {
            style,
            ..DocWordArt::sample(5)
        };
        blocks.push(DocBlock::WordArt(art));
    }
    let setup = PageSetup {
        header: "{title}\t\tPhysics".into(),
        footer: "\t{page} / {pages}".into(),
        ..Default::default()
    };
    let out = pdf(blocks, &setup, 0, &NotebookAssets::default());
    let pages = read(&out);
    let all = pages.join("\n");
    assert_eq!(pages[0].matches("The note at the foot.").count(), 1);
    assert_eq!(all.matches("The note at the foot.").count(), 1);
    for i in 0..14 {
        let head = format!("Part {i} ");
        let page = pages.iter().find(|p| p.contains(&head)).unwrap();
        // A heading is never the last thing on its page.
        let after = page.split(&head).nth(1).unwrap();
        assert!(after.contains("Heat flows"), "{head} {after}");
    }
    for r in 1..60 {
        for c in 0..3 {
            assert_eq!(all.matches(&format!("cell{r}x{c} ")).count(), 1, "{r} {c}");
        }
    }
    let with_rows = pages.iter().filter(|p| p.contains("x0 ")).count();
    assert!(with_rows > 1);
    assert_eq!(all.matches("Head1").count(), with_rows);
    let last = format!("{0} / {0}", pages.len());
    assert!(pages[pages.len() - 1].contains(&last));
    assert!(
        pages
            .iter()
            .all(|p| p.contains("Prüfung") && p.contains("Physics"))
    );
}

#[test]
fn strange_input_ends_and_makes_a_pdf() {
    let blocks = vec![
        para("", ParaProps::default()),
        para(&"x".repeat(9000), ParaProps::default()),
        para("a\tb\t\tc\u{2028}d", ParaProps::default()),
        DocBlock::SectionBreak {
            id: 1,
            next_page: true,
            landscape: Some(true),
            columns: Some(3),
        },
        para(
            &LONG.repeat(20),
            ParaProps {
                indent_left_mm: 500.0,
                first_line_mm: -500.0,
                ..Default::default()
            },
        ),
        DocBlock::Table(DocTable {
            rows: vec![vec!["y ".repeat(20_000)]],
            ..DocTable::new(2, 1, 1)
        }),
        DocBlock::Image {
            id: 3,
            asset_key: "gone".into(),
            width_pct: f32::NAN,
            align: 9,
            wrap: ImageWrap::FloatLeft,
            side_note: String::new(),
            caption: "Not there".into(),
        },
    ];
    let out = pdf(blocks, &PageSetup::default(), 3, &NotebookAssets::default());
    let pages = read(&out);
    let all = pages.concat();
    assert_eq!(all.matches('x').count(), 9000);
    // "body" and "they" are in the long text as well.
    assert_eq!(all.matches('y').count(), 20_000 + 40);
    let doc = Document::load_mem(&out).unwrap();
    let second = doc.get_pages()[&(pages.len() as u32)];
    let page = doc.get_dictionary(second).unwrap();
    let size = page.get(b"MediaBox").unwrap().as_array().unwrap();
    assert!(size[2].as_float().unwrap() > size[3].as_float().unwrap());
}

#[test]
fn hidden_letters_stay_out_and_capitals_are_drawn() {
    use crate::engine::richtext::{CAPS, HIDDEN};
    let with = |fx| CharStyle {
        fx,
        ..Default::default()
    };
    let block = DocBlock::Paragraph {
        id: 1,
        text: "Open secret loud".into(),
        runs: vec![(5, with(0)), (7, with(HIDDEN)), (4, with(CAPS))],
        props: ParaProps::default(),
    };
    let text = read(&pdf(
        vec![block],
        &PageSetup::default(),
        0,
        &Default::default(),
    ));
    assert!(
        text[0].contains("LOUD") && !text[0].contains("secret"),
        "{text:?}"
    );
}

fn rich_sample() -> (WordDocumentData, PageSetup, NotebookAssets) {
    let mut img = image::RgbaImage::new(8, 6);
    for px in img.pixels_mut() {
        *px = image::Rgba([40, 120, 210, 255]);
    }
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let mut assets = NotebookAssets::default();
    assets.files.insert("sample.png".into(), png);

    let mut table = DocTable::new(10, 2, 2);
    table.header_row = true;
    table.caption = "Results table".into();
    table.rows = vec![
        vec!["Key".into(), "Value".into()],
        vec!["Alpha".into(), "42".into()],
    ];

    let blocks = vec![
        para("Main Heading", level(1)),
        para("Sub Heading", level(2)),
        para("Minor Heading", level(3)),
        para(
            "Body with note[^1] and https://example.org/docs",
            ParaProps::default(),
        ),
        para("• First bullet", ParaProps::default()),
        para("• Second bullet", ParaProps::default()),
        DocBlock::Table(table),
        DocBlock::Image {
            id: 20,
            asset_key: "sample.png".into(),
            width_pct: 0.4,
            align: 1,
            wrap: ImageWrap::Inline,
            side_note: String::new(),
            caption: "Blue box".into(),
        },
        DocBlock::Equation {
            id: 21,
            latex: r"E = mc^2".into(),
            caption: "Energy".into(),
            numbered: true,
        },
        para("[^1]: Footnote explanation.", ParaProps::default()),
    ];

    let mut words = WordDocumentData {
        blocks,
        ..Default::default()
    };
    words.about.author = "Ada Lovelace".into();
    words.about.subject = "Archival check".into();
    words.about.keywords = "tagged, pdfa".into();
    words
        .alts
        .insert("sample.png".into(), "A small blue diagram".into());

    let setup = PageSetup {
        header: "{title}\t\tDraft".into(),
        footer: "\t{page} / {pages}".into(),
        watermark: "SAMPLE".into(),
        page_border: 1,
        ..Default::default()
    };
    (words, setup, assets)
}

#[test]
fn tagged_pdf_has_struct_tree_roles_alt_text_links_and_balanced_mcids() {
    let (words, setup, assets) = rich_sample();
    let meta = FlowMeta {
        default_font: 1,
        ..Default::default()
    };
    let out = export_text_document_pdf("Tagged Demo", "", &meta, &setup, &words, &assets);
    let report = crate::engine::pdf_compliance::validate_tagged_pdfa(&out, false).unwrap();
    assert_eq!(report.page_count, 1);
    for role in [
        "Document", "H1", "H2", "H3", "P", "L", "LI", "LBody", "Table", "TR", "TH", "TD", "Figure",
        "Formula", "Note", "Link",
    ] {
        assert!(
            report.roles.get(role).copied().unwrap_or(0) >= 1,
            "missing role {role} in {:?}",
            report.roles
        );
    }
    assert!(report.has_alt_on_figure, "Figure missing /Alt");
    assert!(report.has_alt_on_formula, "Formula missing /Alt");
    assert!(report.has_link_objr, "Link missing OBJR");
    assert!(report.artifact_count >= 1, "expected /Artifact chrome");

    let pages = read(&out);
    assert!(pages[0].contains("Main Heading"));
    assert!(pages[0].contains("Footnote explanation."));
    assert!(pages[0].contains("Alpha"));
}

#[test]
fn pdf_a_2b_meets_archival_requirements_and_renders() {
    let (words, setup, assets) = rich_sample();
    let meta = FlowMeta {
        default_font: 1,
        ..Default::default()
    };
    let opts = PdfExportOptions {
        tagged: true,
        pdf_a: true,
        lang: Some("de-CH".into()),
    };
    let out = export_text_document_pdf_with_options(
        "Archiv & Prüfung",
        "",
        &meta,
        &setup,
        &words,
        &assets,
        &opts,
    );
    let report = crate::engine::pdf_compliance::validate_tagged_pdfa(&out, true).unwrap();
    assert!(report.embedded_fonts >= 1);
    assert!(report.xmp_len > 200);
    assert!(report.icc_len > 600);
    assert!(out.len() < 120_000, "{} bytes", out.len());

    let doc = Document::load_mem(&out).unwrap();
    let lang = doc
        .catalog()
        .unwrap()
        .get(b"Lang")
        .unwrap()
        .as_str()
        .unwrap();
    assert_eq!(lang, b"de-CH");

    let pages = read(&out);
    assert!(pages[0].contains("Main Heading"));
    assert!(pages[0].contains("Blue box"));
}
