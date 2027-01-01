//! PDF files made for the tests.

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::engine::pdf_files::Source;

/// One line of text. `font` is 1 for plain, 2 for bold and 3 for italic; `y` counts from the bottom
/// of an A4 page, in points.
pub fn text(font: u8, size: u8, x: f32, y: f32, words: &str) -> String {
    let words = words
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    format!("BT /F{font} {size} Tf {x} {y} Td ({words}) Tj ET\n")
}

/// Lines of plain 11 pt text under each other.
pub fn lines(x: f32, top: f32, all: &[&str]) -> String {
    let line = |(i, t): (usize, &&str)| text(1, 11, x, top - i as f32 * 14.0, t);
    all.iter().enumerate().map(line).collect()
}

/// An A4 file with these page contents. Every page may draw the picture `/Im`, and the first one
/// has a link over the given rectangle.
pub fn file(pages: &[String], link: Option<([f32; 4], &str)>) -> Source {
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let mut font = |name: &str| {
        doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name,
            "Encoding" => "WinAnsiEncoding",
        })
    };
    let fonts = dictionary! {
        "F1" => font("Helvetica"),
        "F2" => font("Helvetica-Bold"),
        "F3" => font("Helvetica-Oblique"),
    };
    let dots: Vec<u8> = (0..64u32 * 64)
        .flat_map(|i| [(i % 251) as u8, 90, 160])
        .collect();
    let picture = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 64, "Height" => 64,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        },
        dots,
    ));
    let mut kids: Vec<Object> = Vec::new();
    for (i, draw) in pages.iter().enumerate() {
        let content = doc.add_object(Stream::new(Dictionary::new(), draw.clone().into_bytes()));
        let mut page = dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content };
        if let Some((area, to)) = link.filter(|_| i == 0) {
            let note: ObjectId = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Link",
                "Rect" => area.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>(),
                "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal(to) },
            });
            page.set("Annots", vec![Object::Reference(note)]);
        }
        kids.push(doc.add_object(page).into());
    }
    let tree = dictionary! {
        "Type" => "Pages", "Count" => pages.len() as i64, "Kids" => kids,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! {
            "Font" => fonts,
            "XObject" => dictionary! { "Im" => picture },
        },
    };
    doc.objects.insert(root, tree.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("a PDF");
    Source::open("made.pdf", bytes).expect("a readable PDF")
}

/// A ruled table with its words, its top left corner at `x`, `y`.
pub fn table(x: f32, y: f32, rows: &[[&str; 3]]) -> String {
    let mut out = String::from("0.7 w\n");
    let (wide, high) = (110.0, 18.0);
    for r in 0..=rows.len() {
        let at = y - r as f32 * high;
        out += &format!("{x} {at} m {} {at} l S\n", x + wide * 3.0);
    }
    for c in 0..=3 {
        let at = x + c as f32 * wide;
        out += &format!("{at} {y} m {at} {} l S\n", y - rows.len() as f32 * high);
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, word) in row.iter().enumerate() {
            let (cx, cy) = (x + c as f32 * wide + 4.0, y - r as f32 * high - 13.0);
            out += &text(1, 10, cx, cy, word);
        }
    }
    out
}

/// A page with a heading, a picture, a table, a link and two columns, and a footer.
pub fn everything(n: usize) -> String {
    let left = [
        "The left column of page starts here and goes",
        "on for some lines so that it is plainly a col-",
        "umn of running text, which the reader has to",
        "finish before the other one is begun at all.",
    ];
    let right = [
        "The right column comes after the left one has",
        "been read to its end, and its lines stand at",
        "the same heights as those of the other side,",
        "which must not mix them up in the document.",
    ];
    let mut out = text(2, 20, 60.0, 770.0, &format!("Chapter number {}", n + 1));
    out += &lines(60.0, 740.0, &left);
    out += &lines(320.0, 740.0, &right);
    out += &text(
        1,
        11,
        60.0,
        660.0,
        "Read more on the web page of the project.",
    );
    out += &table(
        60.0,
        630.0,
        &[
            ["Name", "Mass", "Price"],
            ["Potato", "12 g", "3"],
            ["Leek", "9 g", "11"],
        ],
    );
    out += "q 200 0 0 120 60 420 cm /Im Do Q\n";
    out += &text(1, 11, 60.0, 390.0, "A plain line with ");
    out += &text(2, 11, 146.0, 390.0, "bold words ");
    out += &text(3, 11, 211.0, 390.0, "and slanted ones");
    out += &text(1, 9, 60.0, 40.0, "Yearly report of the garden club");
    out += &text(1, 9, 500.0, 40.0, &format!("Page {}", n + 1));
    out
}
