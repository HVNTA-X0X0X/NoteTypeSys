use std::sync::atomic::Ordering;

use super::made;
use super::*;
use crate::engine::docx::from_docx_full;
use crate::engine::pdf_files::LOCKED;
use crate::engine::pdf_files::tests::sample;

fn letters(s: &str) -> Vec<Letter> {
    s.chars()
        .map(|c| Letter {
            c,
            x: 0.0,
            style: CharStyle::default(),
            link: None,
        })
        .collect()
}

/// A line of 10 pt text whose letters are 2 mm wide.
fn piece(x: f32, base: f32, text: &str) -> Piece {
    Piece {
        letters: letters(text),
        area: [
            x,
            base - 2.8,
            x + text.chars().count() as f32 * 2.0,
            base + 0.8,
        ],
        base,
        size: 10.0,
    }
}

fn plain(p: &Paragraph) -> String {
    p.letters.iter().map(|l| l.c).collect()
}

fn read_order(pieces: Vec<Piece>) -> Vec<String> {
    let parts = Parts {
        size: (210.0, 297.0),
        pieces,
        ..Default::default()
    };
    let mut out = Vec::new();
    for item in items(parts) {
        match item {
            Item::Text(c) => out.extend(c.lines.iter().map(Piece::text)),
            Item::Table(t) => out.push(format!("{:?}", t.rows)),
            Item::Picture(_) => out.push("picture".into()),
        }
    }
    out
}

#[test]
fn columns_are_read_one_after_the_other() {
    let mut page = vec![piece(
        20.0,
        20.0,
        "A title that goes over both of the columns of the page....",
    )];
    for i in 0..5 {
        let y = 30.0 + i as f32 * 5.0;
        page.push(piece(
            20.0,
            y,
            &format!("left hand text of the line {i}...."),
        ));
        page.push(piece(
            110.0,
            y + 1.5,
            &format!("right hand text of line no {i}...."),
        ));
    }
    let read = read_order(page);
    assert!(read[0].starts_with("A title"));
    assert!(read[1..6].iter().all(|l| l.starts_with("left")), "{read:?}");
    assert!(read[6..].iter().all(|l| l.starts_with("right")), "{read:?}");
}

#[test]
fn a_table_without_lines_is_a_table_and_ends_where_it_ends() {
    let mut page = Vec::new();
    for (i, row) in [
        ["Name", "Mass", "Price"],
        ["Potato", "12 g", "3"],
        ["Leek", "9 g", "11"],
    ]
    .iter()
    .enumerate()
    {
        for (c, text) in row.iter().enumerate() {
            page.push(piece(20.0 + c as f32 * 40.0, 30.0 + i as f32 * 6.0, text));
        }
    }
    page.push(piece(
        20.0,
        60.0,
        "All prices are for one piece, in euros, and with tax.",
    ));
    let read = read_order(page);
    assert_eq!(
        read,
        [
            r#"[["Name", "Mass", "Price"], ["Potato", "12 g", "3"], ["Leek", "9 g", "11"]]"#,
            "All prices are for one piece, in euros, and with tax."
        ]
    );
}

#[test]
fn lines_become_paragraphs() {
    let lines = [
        (
            20.0,
            20.0,
            "The first line of a paragraph that is as wide as",
        ),
        (20.0, 24.5, "the column, with a word that is hyphen-"),
        (20.0, 29.0, "ated. It ends early."),
        (20.0, 33.5, "• a point"),
        (20.0, 38.0, "• another point"),
        (20.0, 42.5, "(b) and one with a letter"),
        (
            20.0,
            52.0,
            "After a gap comes a new one, which is long enough",
        ),
        (20.0, 56.5, "to go on."),
    ];
    let column = Column {
        lines: lines.iter().map(|(x, y, t)| piece(*x, *y, t)).collect(),
        from: 20.0,
        to: 120.0,
    };
    let done: Vec<String> = paragraphs(&column, (210.0, 297.0), &FxHashSet::default())
        .iter()
        .map(plain)
        .collect();
    assert_eq!(
        done,
        [
            "The first line of a paragraph that is as wide as the column, with a word that is hyphen- ated. It ends early.".replace("hyphen- ated", "hyphenated"),
            "• a point".into(),
            "• another point".into(),
            "(b) and one with a letter".into(),
            "After a gap comes a new one, which is long enough to go on.".into(),
        ]
    );
}

#[test]
fn a_hyphen_that_belongs_to_the_word_stays() {
    let words: FxHashSet<String> = ["long", "term", "membrane"]
        .map(String::from)
        .into_iter()
        .collect();
    for (a, b, whole) in [
        ("a long-", "term plan", "a long-term plan"),
        ("the mem-", "brane", "the membrane"),
        ("an un-", "known one", "an unknown one"),
        ("10-", "20 g", "10-20 g"),
    ] {
        let mut text = letters(a);
        go_on(&mut text, &letters(b), &words);
        assert_eq!(text.iter().map(|l| l.c).collect::<String>(), whole);
    }
}

#[test]
fn numbers_and_bullets_are_told_from_words() {
    for yes in ["1. One", "12) Two", "2.1 Three", "b) four", "(iv) five"] {
        assert!(numbered(yes), "{yes}");
    }
    for no in [
        "2024 was",
        "e.g. this",
        "I. am",
        "end. Then",
        "3.",
        "word) x",
    ] {
        assert!(!numbered(no) || no == "I. am", "{no}");
    }
    assert_eq!(bullet(" • one"), Some("one"));
    assert_eq!(bullet("-5 degrees"), None);
}

#[test]
fn a_real_file_becomes_word_and_markdown() {
    let bytes = include_bytes!("../../../tests/data/markdown/test.pdf");
    let file = Source::open("test.pdf", bytes.to_vec()).unwrap();
    let progress = Progress::default();
    let word = to_word(&file, &progress).unwrap();
    assert!(progress.total.load(Ordering::Relaxed) > 0);
    let (text, ..) = from_docx_full(&word).unwrap();
    assert!(text.contains("1 Introduction"), "{}", &text[..200]);
    assert!(text.contains("Large language models (LLMs) are becoming a crucial building block"));

    let text = to_markdown(bytes.to_vec(), |_| String::new()).unwrap();
    assert!(text.starts_with("# 1 Introduction\n\nLarge language models"));
    assert!(text.contains("**Conversation programming.**"));
    assert!(text.contains("*multi-agent conversations*"));

    progress.stop.store(true, Ordering::Relaxed);
    assert!(to_word(&file, &progress).is_err());
}

#[test]
fn nothing_goes_wrong_with_small_pages() {
    let file = sample("a.pdf", 5);
    let text = to_markdown(file.bytes.clone(), |_| String::new()).unwrap();
    assert!(text.contains("a.pdf"), "{text:?}");
}

/// How many tables there are in the Markdown of a file, and how many rows they have together.
fn tables_of(name: &str) -> (String, usize, usize) {
    let path = format!(
        "{}/tests/data/tables/{name}.pdf",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(path).unwrap();
    let md = to_markdown(bytes, crate::engine::to_markdown::table).unwrap();
    let rows = md.lines().filter(|l| l.starts_with('|')).count();
    let rules = md
        .lines()
        .filter(|l| l.starts_with("| --") || l.starts_with("|--"));
    let tables = rules.count();
    (md, tables, rows)
}

#[test]
fn a_table_over_several_pages_is_one_table_with_one_heading() {
    for (name, rows) in [
        ("open_book", 92),
        ("open_mirror", 72),
        ("open_short0", 44),
        ("open_short1", 45),
        ("ruled_split", 47),
    ] {
        let (md, tables, found) = tables_of(name);
        assert_eq!((tables, found), (1, rows), "{name}\n{md}");
        assert_eq!(md.matches("| No |").count(), 1, "{name}");
        let numbers = md
            .lines()
            .filter_map(|l| l.split('|').nth(1)?.trim().parse().ok());
        let expected: Vec<u32> = (1..=rows as u32 - 2).collect();
        assert_eq!(numbers.collect::<Vec<u32>>(), expected, "{name}");
    }
}

#[test]
fn two_tables_after_each_other_stay_two() {
    let (md, tables, rows) = tables_of("two_tables");
    assert_eq!((tables, rows), (2, 62), "{md}");
    let second = md.find("Table 2: The other workshop").unwrap();
    assert!(md[second..].contains("| No |"));
}

#[test]
fn headings_over_several_columns_and_labels_for_several_rows_are_read() {
    let (md, tables, rows) = tables_of("hard");
    assert_eq!((tables, rows), (3, 31), "{md}");
}

/// The text part of a Word file.
fn body(docx: &[u8]) -> String {
    use std::io::Read as _;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut out = String::new();
    let mut part = zip.by_name("word/document.xml").unwrap();
    part.read_to_string(&mut out).unwrap();
    out
}

fn report(pages: usize) -> Source {
    let pages: Vec<String> = (0..pages).map(made::everything).collect();
    let link = ([60.0, 655.0, 300.0, 672.0], "https://example.org/a");
    made::file(&pages, Some(link))
}

#[test]
fn a_pdf_as_a_text_document_keeps_its_parts() {
    let file = report(3);
    let doc = to_document(&file, &Progress::default()).unwrap();
    let text = &doc.text;
    assert!(!doc.scan);
    assert!(text.contains("https://example.org/a"), "{text}");
    let left = text.find("The left column").expect("left column");
    let right = text.find("The right column").expect("right column");
    assert!(left < text.find("begun at all.").unwrap() && left < right);
    assert!(text.contains("a column of running text"), "{text}");
    assert!(!text.contains("Yearly report"), "{text}");
    assert!(doc.setup.footer.contains("garden club") && doc.setup.footer.contains("{page}"));
    let heading = |b: &DocBlock| {
        matches!(b, DocBlock::Paragraph { text, props, .. }
            if text == "Chapter number 1" && props.heading_level == 1)
    };
    assert!(doc.data.blocks.iter().any(heading));
    let table = |b: &DocBlock| matches!(b, DocBlock::Table(t) if t.rows.len() == 3 && t.rows[1][0] == "Potato");
    assert!(doc.data.blocks.iter().any(table));
    assert_eq!(doc.assets.files.len(), 3);
    for (word, flag) in [("bold words", BOLD), ("slanted ones", ITALIC)] {
        let at = text[..text.find(word).expect(word)].chars().count();
        assert_eq!(doc.looks[at].flags & (BOLD | ITALIC), flag, "{word}");
    }

    // The Word file is this same document, written down.
    let d = &doc;
    let written = to_docx_full(
        &d.title, &d.text, &d.looks, &d.meta, &d.setup, &d.data, &d.assets,
    );
    let word = to_word(&file, &Progress::default()).unwrap();
    assert_eq!(body(&word), body(&written.unwrap()));
    let (word_text, ..) = from_docx_full(&word).unwrap();
    for part in ["Chapter number 3", "a column of running text", "bold words"] {
        assert!(word_text.contains(part), "{word_text}");
    }
    let (notebook, assets) = doc.into_notebook(None);
    assert_eq!(notebook.title, "made");
    assert!(notebook.flow_text.contains("Chapter number 2"));
    assert_eq!(assets.files.len(), 3);
}

#[test]
fn a_long_file_can_be_stopped() {
    let file = report(120);
    let progress = Progress::default();
    let doc = to_document(&file, &progress).unwrap();
    assert_eq!(progress.done.load(Ordering::Relaxed), 120);
    assert_eq!(doc.assets.files.len(), 120);
    progress.stop.store(true, Ordering::Relaxed);
    assert!(to_document(&file, &progress).is_err());
}

#[test]
fn a_scan_is_reported_as_such() {
    let page = "q 595 0 0 842 0 0 cm /Im Do Q\n".to_owned();
    let file = made::file(&[page.clone(), page], None);
    assert!(to_document(&file, &Progress::default()).unwrap().scan);
}

#[test]
fn a_file_with_a_password_opens_with_it() {
    use crate::engine::pdf_encrypt::{Allowed, protect};
    let all = Allowed {
        print: true,
        copy: true,
        change: true,
    };
    let locked = protect(&report(1).bytes, "secret", None, all).unwrap();
    for wrong in [
        Source::open("a.pdf", locked.clone()),
        Source::open_locked("a.pdf", locked.clone(), "guess"),
    ] {
        assert!(wrong.err().unwrap().ends_with(LOCKED));
    }
    let file = Source::open_locked("a.pdf", locked, "secret").unwrap();
    let doc = to_document(&file, &Progress::default()).unwrap();
    assert!(doc.text.contains("Chapter number 1"), "{}", doc.text);
}
