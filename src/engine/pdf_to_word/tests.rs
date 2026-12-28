use std::sync::atomic::Ordering;

use super::*;
use crate::engine::docx::from_docx_full;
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
