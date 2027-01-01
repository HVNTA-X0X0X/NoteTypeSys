use std::sync::Arc;

use hayro::hayro_syntax::Pdf;

use super::*;
use crate::engine::pdf_files::tests::sample;
use crate::engine::pdf_text::extract_spans;
use crate::model::document::PdfTextSpan;

/// The size and the words of every page, in millimetres as it is seen.
fn seen(bytes: Vec<u8>) -> Vec<([f32; 2], Vec<PdfTextSpan>)> {
    let pdf = Pdf::new(Arc::new(bytes)).unwrap();
    let pages = pdf.pages().iter().enumerate();
    let mm = |v: f32| v / PT_PER_MM;
    pages
        .map(|(i, p)| {
            let (w, h) = p.render_dimensions();
            ([mm(w), mm(h)], extract_spans(&pdf, i, (0.0, 0.0)))
        })
        .collect()
}

fn find<'a>(words: &'a [PdfTextSpan], what: &str) -> &'a PdfTextSpan {
    let all: Vec<_> = words.iter().map(|s| s.text.as_str()).collect();
    // Words that stand sideways come in several pieces.
    let begins = |i: &usize| all[*i..].concat().starts_with(what);
    let whole = words.iter().find(|s| s.text.contains(what));
    let hit = whole.or_else(|| (0..words.len()).find(begins).map(|i| &words[i]));
    hit.unwrap_or_else(|| panic!("{what:?} is not in {all:?}"))
}

fn plain() -> Stamp {
    Stamp {
        texts: Default::default(),
        size_pt: 10.0,
        first: 1,
        digits: 0,
        skip_first: false,
    }
}

#[test]
fn numbers_stand_at_the_edge_of_the_page_as_it_is_seen() {
    // The pages of the sample lie on their side.
    let file = sample("Plan.pdf", 3);
    let mut how = plain();
    how.texts[2] = "{file}, Übung Ж".into();
    how.texts[4] = "{page} of {pages}".into();
    how.first = 9;
    how.digits = 4;
    how.skip_first = true;
    let bytes = stamp(&file, &how).unwrap();
    let pages = seen(bytes.clone());
    assert!(!pages[0].1.iter().any(|s| s.text.contains(" of ")));
    let ([w, h], words) = &pages[1];
    assert!(w > h);
    find(words, "Plan.pdf 1");
    let number = find(words, "0010 of 0011");
    let middle = number.x_mm + number.width_mm / 2.0;
    assert!((middle - w / 2.0).abs() < 1.0, "{middle} of {w}");
    assert!(number.y_mm > h - 20.0 && number.y_mm < h - 5.0);
    let title = find(words, "Plan, Übung Ж");
    assert!(title.y_mm < 20.0 && title.x_mm + title.width_mm > w - 20.0);

    // What a page has besides its text is still there.
    let again = Source::open("a.pdf", bytes).unwrap();
    let page = again.doc.get_dictionary(again.pages[1]).unwrap();
    assert_eq!(list(&again.doc, page, b"Annots").len(), 2);
    assert!(stamp(&file, &plain()).is_err());
}

#[test]
fn a_file_name_cannot_ask_for_numbers() {
    let mut how = plain();
    how.first = 3;
    let text = fill_in("{file} {page}/{pages}", 3, 7, &how, "{page}", "today");
    assert_eq!(text, "{page} 3/7");
}

#[test]
fn room_for_notes_is_added_where_it_is_wanted() {
    let file = sample("a.pdf", 1);
    let before = seen(file.bytes.clone());
    let ([w, h], old) = (before[0].0, find(&before[0].1, "a.pdf 0"));
    for (side, grown, moved) in [
        (Side::Right, [60.0, 0.0], [0.0, 0.0]),
        (Side::Left, [60.0, 0.0], [60.0, 0.0]),
        (Side::Below, [0.0, 60.0], [0.0, 0.0]),
        (Side::Around, [120.0, 120.0], [60.0, 60.0]),
    ] {
        for ruling in [Ruling::Blank, Ruling::Lines, Ruling::Dots, Ruling::Grid] {
            let after = seen(margins(&file, side, 60.0, ruling).unwrap());
            let ([nw, nh], word) = (after[0].0, find(&after[0].1, "a.pdf 0"));
            let near = |a: f32, b: f32| (a - b).abs() < 0.2;
            assert!(
                near(nw, w + grown[0]) && near(nh, h + grown[1]),
                "{side:?}: {nw} × {nh}"
            );
            assert!(
                near(word.x_mm, old.x_mm + moved[0]) && near(word.y_mm, old.y_mm + moved[1]),
                "{side:?}: {word:?}"
            );
        }
    }
}

#[test]
fn a_booklet_reads_in_order_once_it_is_folded() {
    let s = Some;
    assert_eq!(
        sheets(8, Sheet::Booklet),
        [[s(7), s(0)], [s(1), s(6)], [s(5), s(2)], [s(3), s(4)]]
    );
    assert_eq!(
        sheets(5, Sheet::Booklet),
        [[None, s(0)], [s(1), None], [None, s(2)], [s(3), s(4)]]
    );
    assert_eq!(
        sheets(5, Sheet::Pages(4)),
        [[s(0), s(1), s(2), s(3)], [s(4), None, None, None]]
    );
}

#[test]
fn several_pages_share_a_sheet_and_stay_text() {
    let file = sample("a.pdf", 5);
    let pages = seen(on_sheets(&file, Sheet::Pages(4), [210.0, 297.0], true).unwrap());
    assert_eq!(pages.len(), 2);
    let ([w, h], words) = &pages[0];
    // Pages on their side go on paper on its side.
    assert!((w - 297.0).abs() < 0.1 && (h - 210.0).abs() < 0.1);
    let at: Vec<_> = (0..4).map(|i| find(words, &format!("a.pdf {i}"))).collect();
    assert!(at[0].x_mm < at[1].x_mm && (at[0].y_mm - at[1].y_mm).abs() < 0.1);
    assert!(at[2].y_mm > at[0].y_mm && (at[2].x_mm - at[0].x_mm).abs() < 0.1);
    let last: String = pages[1].1.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(last, "a.pdf 4");

    let book = seen(on_sheets(&file, Sheet::Booklet, [297.0, 210.0], false).unwrap());
    assert_eq!(book.len(), 4);
    assert!(find(&book[0].1, "a.pdf 0").x_mm > 148.0);
    assert!(find(&book[1].1, "a.pdf 1").x_mm < 148.0);
}

#[test]
fn filled_in_fields_are_printed_with_their_page() {
    let file = sample("a.pdf", 1);
    let mut doc = file.copy();
    let draw = b"0 0 10 5 re f BT /F1 4 Tf 1 1 Td (Ada) Tj ET".to_vec();
    let look = doc.add_object(Stream::new(
        dictionary! { "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 10.into(), 5.into()] },
        draw,
    ));
    let page = file.pages[0];
    let field = list(&doc, doc.get_dictionary(page).unwrap(), b"Annots")[0]
        .as_reference()
        .unwrap();
    let field = doc.get_dictionary_mut(field).unwrap();
    field.set("Rect", vec![100.into(), 300.into(), 120.into(), 310.into()]);
    field.set("AP", dictionary! { "N" => look });
    let (_, moved) = look_of(
        &doc,
        &list(&doc, doc.get_dictionary(page).unwrap(), b"Annots")[0],
    )
    .unwrap();
    assert_eq!(moved, [2.0, 0.0, 0.0, 2.0, 100.0, 300.0]);
    let bytes = save(&mut doc).unwrap();
    let file = Source::open("a.pdf", bytes).unwrap();
    let pages = seen(on_sheets(&file, Sheet::Pages(2), [210.0, 297.0], false).unwrap());
    find(&pages[0].1, "Ada");
}

#[test]
fn a_state_left_open_does_not_move_the_number() {
    let file = sample("a.pdf", 1);
    let mut doc = file.copy();
    let id = file.pages[0];
    let mut data = content(&doc, id).unwrap();
    data.splice(0..0, *b"q 0.1 0 0 0.1 0 0 cm q ");
    let part = doc.get_page_contents(id)[0];
    doc.objects
        .insert(part, Stream::new(Dictionary::new(), data).into());
    let file = Source::open("a.pdf", save(&mut doc).unwrap()).unwrap();
    let mut how = plain();
    how.texts[4] = "- {page} -".into();
    let pages = seen(stamp(&file, &how).unwrap());
    let number = find(&pages[0].1, "- 1 -");
    assert!(
        number.font_size_pt > 9.0 && number.y_mm > 180.0,
        "{number:?}"
    );
}

#[test]
fn fronts_and_backs_come_together() {
    let order = |f, b, r| -> Vec<String> {
        let all = fronts_and_backs(f, b, r).into_iter();
        all.map(|(file, page)| format!("{}{page}", ["f", "b"][file]))
            .collect()
    };
    assert_eq!(order(3, 3, true), ["f0", "b2", "f1", "b1", "f2", "b0"]);
    assert_eq!(order(3, 2, true), ["f0", "b1", "f1", "b0", "f2"]);
    assert_eq!(order(2, 3, false), ["f0", "b0", "f1", "b1", "b2"]);
}

#[test]
fn a_page_larger_than_any_paper_gets_no_lines() {
    let file = sample("a.pdf", 1);
    let with = |side: f32| {
        let mut doc = file.copy();
        let page = doc.get_dictionary_mut(file.pages[0]).unwrap();
        page.set(
            "MediaBox",
            [0.0, 0.0, side, side].map(Object::from).to_vec(),
        );
        let file = Source::open("b.pdf", save(&mut doc).unwrap()).unwrap();
        margins(&file, Side::Around, 100.0, Ruling::Dots)
    };
    assert!(with(14_400.0).is_ok());
    for side in [1e6, 1e30] {
        assert!(with(side).unwrap_err().contains("larger than any paper"));
    }
}

#[test]
fn a_page_that_unpacks_to_too_much_is_refused() {
    use std::io::Write;
    let file = sample("a.pdf", 1);
    let mut doc = file.copy();
    let mut zip = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    for _ in 0..300 {
        zip.write_all(&vec![b' '; 1 << 20]).unwrap();
    }
    let content = Stream::new(
        dictionary! { "Filter" => "FlateDecode" },
        zip.finish().unwrap(),
    );
    let content = doc.add_object(content);
    let page = doc.get_dictionary_mut(file.pages[0]).unwrap();
    page.set("Contents", content);
    let bytes = save(&mut doc).unwrap();
    // It can still be shown, up to the limit.
    assert_eq!(seen(bytes.clone()).len(), 1);
    let file = Source::open("b.pdf", bytes).unwrap();
    let made = margins(&file, Side::Right, 50.0, Ruling::Blank);
    assert_eq!(made.unwrap_err(), crate::model::import_safety::FAR_LARGER);
}

#[test]
fn watermark_draws_over_and_behind_with_opacity_and_page_range() {
    let file = sample("Doc.pdf", 3);
    assert!(
        watermark(
            &file,
            &Watermark {
                text: "   ".into(),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        watermark(
            &file,
            &Watermark {
                text: "DRAFT".into(),
                pages: "99".into(),
                ..Default::default()
            }
        )
        .is_err()
    );

    let behind = watermark(
        &file,
        &Watermark {
            text: "CONFIDENTIAL".into(),
            opacity: 0.25,
            angle_deg: 45.0,
            behind: true,
            pages: "2".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let doc = Document::load_mem(&behind).unwrap();
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    // Only page 2 received NTSBg XObject and ExtGState.
    let res1 = resources(&doc, pages[0]);
    let res2 = resources(&doc, pages[1]);
    assert!(sub(&doc, &res1, b"XObject").is_none_or(|x| !x.has(b"NTSBg")));
    let xobjs2 = sub(&doc, &res2, b"XObject").expect("page 2 XObjects");
    let form_id = xobjs2.get(b"NTSBg").unwrap().as_reference().unwrap();
    let form_stream = doc.get_object(form_id).unwrap().as_stream().unwrap();
    let gs_dict = sub(
        &doc,
        sub(&doc, &form_stream.dict, b"Resources").unwrap(),
        b"ExtGState",
    )
    .unwrap();
    let gs_id = gs_dict.get(b"GS1").unwrap().as_reference().unwrap();
    let gs = doc.get_dictionary(gs_id).unwrap();
    assert!((gs.get(b"ca").unwrap().as_float().unwrap() - 0.25).abs() < 0.01);
    assert!((gs.get(b"CA").unwrap().as_float().unwrap() - 0.25).abs() < 0.01);
    // Hayro renders cleanly.
    let png = super::super::pdf_io::render_pdf_asset_thumb_png(behind.into(), 1, 200).unwrap();
    assert!(png.len() > 100);

    let over = watermark(
        &file,
        &Watermark {
            text: "COPY".into(),
            opacity: 0.5,
            angle_deg: -30.0,
            behind: false,
            pages: String::new(),
            ..Default::default()
        },
    )
    .unwrap();
    let over_doc = Document::load_mem(&over).unwrap();
    for pid in over_doc.get_pages().into_values() {
        let r = resources(&over_doc, pid);
        assert!(sub(&over_doc, &r, b"XObject").is_some_and(|x| x.has(b"NTS")));
    }
}

#[test]
fn bates_numbers_pad_and_prefix_every_page() {
    let file = sample("Exhibit.pdf", 3);
    let out = bates(&file, "EXH-", "", 101, 6, 5, 9.0).unwrap();
    let pages = seen(out);
    assert_eq!(pages.len(), 3);
    find(&pages[0].1, "EXH-000101");
    find(&pages[1].1, "EXH-000102");
    find(&pages[2].1, "EXH-000103");
}
