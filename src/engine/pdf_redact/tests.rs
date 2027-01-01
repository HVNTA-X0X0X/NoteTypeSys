use super::*;
use crate::engine::pdf_text::extract_spans;

/// A PDF with one page for each of `pages`: its commands, what its resources have besides the font
/// `F` (Helvetica), and more for the page itself.
fn pdf(pages: Vec<(&str, Dictionary, Dictionary)>, extra: Vec<Object>) -> Arc<Vec<u8>> {
    let mut doc = Document::with_version("1.5");
    // Known numbers, so that the resources can name them: the first one is 1 0 R.
    for o in extra {
        doc.add_object(o);
    }
    let tree = doc.new_object_id();
    let mut kids = Vec::new();
    for (data, mut resources, more) in pages {
        let f = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding" };
        if !resources.has(b"Font") {
            resources.set("Font", dictionary! { "F" => f });
        }
        let data = doc.add_object(Stream::new(Dictionary::new(), data.as_bytes().to_vec()));
        let mut page = dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => data,
        "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
        "Resources" => resources };
        page.extend(&more);
        kids.push(Object::Reference(doc.add_object(page)));
    }
    let count = kids.len() as i64;
    let node = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    doc.objects.insert(tree, node.into());
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", root);
    Arc::new(save(&mut doc).unwrap())
}

fn one(data: &str, resources: Dictionary, extra: Vec<Object>) -> Arc<Vec<u8>> {
    pdf(vec![(data, resources, Dictionary::new())], extra)
}

fn at(page: usize, x0: f64, y0: f64, x1: f64, y1: f64) -> Cover {
    Cover {
        page,
        place: Place::Page(Area::new((x0, y0), (x1, y1))),
        fill: [0, 0, 0],
    }
}

/// Everything a curious person could look at: the bytes, and every part unpacked, with strings
/// written in any way.
fn inside(bytes: &[u8]) -> Vec<Vec<u8>> {
    let doc = Document::load_mem(bytes).unwrap();
    let mut all = vec![bytes.to_vec()];
    fn strings(o: &Object, all: &mut Vec<Vec<u8>>) {
        match o {
            Object::String(s, _) => {
                all.push(s.clone());
                all.push(s.iter().copied().filter(|b| *b != 0).collect());
            }
            Object::Array(a) => {
                let text = a.iter().filter_map(|o| o.as_str().ok());
                all.push(text.collect::<Vec<_>>().concat());
                a.iter().for_each(|o| strings(o, all));
            }
            Object::Dictionary(d) => d.iter().for_each(|(_, o)| strings(o, all)),
            _ => {}
        }
    }
    for o in doc.objects.values() {
        strings(o, &mut all);
        if let Object::Stream(s) = o {
            strings(&s.dict.clone().into(), &mut all);
            let data = plain(&doc, s).unwrap_or_else(|_| s.content.clone());
            if let Ok(c) = lopdf::content::Content::decode_strict(&data) {
                c.operations
                    .iter()
                    .flat_map(|op| &op.operands)
                    .for_each(|o| strings(o, &mut all));
            }
            all.push(data);
        }
    }
    all
}

fn has(bytes: &[u8], word: &str) -> bool {
    let word = word.as_bytes();
    let holds = |part: &Vec<u8>| part.windows(word.len()).any(|w| w == word);
    inside(bytes).iter().any(holds)
}

/// The words of a page and where each begins, in millimetres.
fn words(bytes: &Arc<Vec<u8>>, page: usize) -> Vec<(String, f32, f32)> {
    let spans = extract_spans(&open(bytes).unwrap(), page, (0.0, 0.0));
    let mut out = Vec::new();
    for s in spans {
        let letters: Vec<char> = s.text.chars().collect();
        let mut i = 0;
        for word in letters.split(|c| *c == ' ') {
            if !word.is_empty() {
                let x = s.x_mm + s.offsets_mm[i];
                out.push((word.iter().collect(), x, s.y_mm + s.height_mm));
            }
            i += word.len() + 1;
        }
    }
    out
}

/// All words but those with `gone` are where they were, and `gone` is nowhere.
fn assert_clean(old: &Arc<Vec<u8>>, new: &Arc<Vec<u8>>, page: usize, gone: &str) {
    assert!(has(old, gone), "the test is about a word that is there");
    assert!(!has(new, gone), "{gone} is still in the file");
    let (before, after) = (words(old, page), words(new, page));
    let left: Vec<_> = before.iter().filter(|w| !w.0.contains(gone)).collect();
    assert_eq!(left.len(), after.len(), "{before:?} {after:?}");
    for (a, b) in left.iter().zip(&after) {
        assert_eq!(a.0, b.0);
        assert!((a.1 - b.1).abs() < 0.02, "{a:?} moved to {b:?}");
    }
}

fn clean_one(old: &Arc<Vec<u8>>, covers: &[Cover]) -> (Arc<Vec<u8>>, Report) {
    assert!(
        !verify(old, covers).unwrap().is_empty(),
        "something to find"
    );
    let (new, report) = redact(old, covers).unwrap();
    assert_eq!(verify(&new, covers).unwrap(), Vec::<String>::new());
    let (again, second) = redact(&new, covers).unwrap();
    assert!(Arc::ptr_eq(&again, &new) && !second.changed, "done once");
    (new, report)
}

const LINE: &str = "BT /F 20 Tf 20 100 Td (Left SECRET right) Tj 0 -40 Td (below) Tj ET";
/// Over the word SECRET in `LINE`: it begins at 61.7 and is 78 wide.
fn over() -> Cover {
    at(0, 61.0, 95.0, 140.0, 118.0)
}

#[test]
fn text_edit_preserves_graphics_and_refuses_incorrect_selections() {
    let data = format!("0 1 0 rg 10 90 150 30 re f 0 g {LINE}");
    let old = one(&data, Dictionary::new(), Vec::new());
    let covers = [over()];
    assert!(remove_text(&old, &covers, &["wrong selection".into()]).is_err());
    let new = remove_text(&old, &covers, &["SECRET".into()]).unwrap();
    assert_clean(&old, &new, 0, "SECRET");
    let doc = Document::load_mem(&new).unwrap();
    let content = doc.get_page_content(doc.get_pages()[&1]);
    let ops = lopdf::content::Content::decode(&content)
        .unwrap()
        .operations;
    let rectangles: Vec<_> = ops.iter().filter(|op| op.operator == "re").collect();
    assert_eq!(
        rectangles.len(),
        1,
        "the original green rectangle, no opaque box"
    );
    assert_eq!(
        rectangles[0]
            .operands
            .iter()
            .map(|o| o.as_float().unwrap())
            .collect::<Vec<_>>(),
        [10., 90., 150., 30.]
    );

    let hidden = one(
        "BT /F 20 Tf 3 Tr 20 100 Td (Left SECRET right) Tj ET",
        Dictionary::new(),
        Vec::new(),
    );
    assert!(remove_text(&hidden, &covers, &["SECRET".into()]).is_err());
}

#[test]
fn a_word_goes_and_its_neighbours_stay_where_they_were() {
    let old = one(LINE, Dictionary::new(), Vec::new());
    let (new, report) = clean_one(&old, &[over()]);
    assert_clean(&old, &new, 0, "SECRET");
    assert_eq!(
        (report.words[0].trim(), report.pictures.len()),
        ("SECRET", 0)
    );
}

#[test]
fn all_ways_to_write_text_keep_their_places() {
    let ways = [
        // One string in many pieces, with spacing of every kind
        "BT /F 20 Tf 1 Tc 3 Tw 90 Tz 5 Ts 20 100 Td [(Left ) -200 (SE) 30 (CR) (ET ) 100 (right)] TJ \
         0 Tc 0 -40 Td (below) Tj ET",
        "BT /F 20 Tf 30 TL 20 130 Td (Left ) ' (SECRET) Tj ( right) Tj (below) ' ET",
        "BT /F 20 Tf 30 TL 20 130 Td 2 1 (Left SECRET right) \" T* (below) Tj ET",
        "q 2 0 0 2 10 20 cm BT 10 0 0 10 5 40 Tm /F 1 Tf (Left SECRET right) Tj ET Q \
         BT /F 20 Tf 20 60 Td (below) Tj ET",
        // Cannot be seen, as the words behind a scan
        "BT 3 Tr /F 20 Tf 20 100 Td (Left SECRET right) Tj 0 -40 Td (below) Tj ET",
    ];
    for data in ways {
        let old = one(data, Dictionary::new(), Vec::new());
        let text = |b| words(b, 0).iter().map(|w| w.0.clone()).collect::<Vec<_>>();
        assert_eq!(text(&old), ["Left", "SECRET", "right", "below"], "{data}");
        let place = words(&old, 0);
        let pt = |mm: f32| f64::from(mm) * 72.0 / 25.4;
        let cover = at(0, pt(place[1].1) - 0.5, 90.0, pt(place[2].1) - 0.5, 125.0);
        let (new, report) = clean_one(&old, &[cover]);
        assert_clean(&old, &new, 0, "SECRET");
        assert!(report.pictures.is_empty(), "{data}");
    }
}

#[test]
fn a_font_with_two_bytes_for_a_letter_is_understood() {
    let font = dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "None",
    "Encoding" => "Identity-H", "DescendantFonts" => vec![Object::Dictionary(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "None", "DW" => 500,
        "W" => vec![0x41.into(), vec![700.into(), 600.into()].into(), 0x43.into(), 0x45.into(), 800.into()],
    })] };
    let resources = dictionary! { "Font" => dictionary! { "F" => font } };
    // A at 20, B at 34, C at 46, D at 62, E at 78
    let data = "BT /F 20 Tf 20 100 Td <00410042004300440045> Tj ET";
    let old = one(data, resources, Vec::new());
    let (new, _) = clean_one(&old, &[at(0, 46.5, 95.0, 61.5, 120.0)]);
    let doc = Document::load_mem(&new).unwrap();
    let data = drawing(&doc, doc.page_iter().next().unwrap()).unwrap().0;
    let data = String::from_utf8_lossy(&data)
        .to_uppercase()
        .replace(' ', "");
    assert!(data.contains("[<00410042>-800.0<00440045>]TJ"), "{data}");
}

#[test]
fn a_form_is_copied_and_other_pages_keep_theirs() {
    let form = |data: &str, resources| {
        let dict = dictionary! { "Type" => "XObject", "Subtype" => "Form", "Resources" => resources,
        "BBox" => vec![0.into(), 0.into(), 300.into(), 200.into()] };
        Object::Stream(Stream::new(dict, data.as_bytes().to_vec()))
    };
    let f = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    "Encoding" => "WinAnsiEncoding" };
    let inner = form(LINE, dictionary! { "Font" => dictionary! { "F" => f } });
    let outer = form(
        "q 1 0 0 1 10 0 cm /In Do Q",
        dictionary! {
        "XObject" => dictionary! { "In" => Object::Reference((1, 0)) } },
    );
    let uses = || dictionary! { "XObject" => dictionary! { "Out" => Object::Reference((2, 0)) } };
    let page = || ("/Out Do", uses(), Dictionary::new());
    let old = pdf(vec![page(), page()], vec![inner, outer]);
    let first = at(0, 71.0, 95.0, 150.0, 118.0);
    let (new, report) = clean_one(&old, &[first]);
    assert!(report.pictures.is_empty());
    let text = |b, p| words(b, p).iter().map(|w| w.0.clone()).collect::<Vec<_>>();
    assert_eq!(text(&new, 0), ["Left", "right", "below"]);
    assert_eq!(
        words(&new, 1),
        words(&old, 1),
        "the other page is as it was"
    );
    // On both pages, the word is nowhere.
    let (new, _) = clean_one(&old, &[first, Cover { page: 1, ..first }]);
    assert_clean(&old, &new, 1, "SECRET");
}

#[test]
fn pages_that_share_their_commands_stay_apart() {
    let mut doc = Document::load_mem(&pdf(
        vec![
            (LINE, Dictionary::new(), Dictionary::new()),
            ("", Dictionary::new(), Dictionary::new()),
        ],
        Vec::new(),
    ))
    .unwrap();
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    let shared = doc
        .get_dictionary(pages[0])
        .unwrap()
        .get(b"Contents")
        .unwrap()
        .clone();
    doc.get_dictionary_mut(pages[1])
        .unwrap()
        .set("Contents", shared);
    let old = Arc::new(save(&mut doc).unwrap());
    let (new, _) = clean_one(&old, &[over()]);
    assert_eq!(words(&new, 0).len(), 3);
    assert_eq!(words(&new, 1), words(&old, 1));
}

#[test]
fn turned_and_cropped_pages() {
    for turn in [90, 180, 270] {
        let more = dictionary! { "Rotate" => turn,
        "CropBox" => vec![10.into(), 20.into(), 290.into(), 190.into()] };
        let old = pdf(vec![(LINE, Dictionary::new(), more)], Vec::new());
        // The box as it is drawn on the upright sheet, y up
        let g = |x: f64, y: f64| match turn {
            90 => (y - 20.0, 290.0 - x),
            180 => (290.0 - x, 190.0 - y),
            _ => (190.0 - y, x - 10.0),
        };
        let size = if turn == 180 {
            [280.0, 170.0]
        } else {
            [170.0, 280.0]
        };
        let place = Place::Sheet(Area::new(g(61.0, 95.0), g(140.0, 118.0)), size);
        let cover = Cover {
            page: 0,
            place,
            fill: [9; 3],
        };
        let (new, report) = clean_one(&old, &[cover]);
        assert!(!has(&new, "SECRET") && has(&new, "Left ") && has(&new, " right"));
        assert!(has(&new, "below") && report.pictures.is_empty());
    }
}

fn scan(more: Dictionary, w: usize, h: usize) -> Object {
    // Every pixel is different from its neighbours.
    let data: Vec<u8> = (0..w * h).map(|i| (i * 37 % 251) as u8).collect();
    let mut dict = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64,
    "Height" => h as i64, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" };
    dict.extend(&more);
    Stream::new(dict, data).into()
}

#[test]
fn only_the_pixels_under_the_box_go() {
    let mask = scan(Dictionary::new(), 30, 20);
    let photo = scan(dictionary! { "SMask" => Object::Reference((1, 0)) }, 30, 20);
    let resources = dictionary! { "XObject" => dictionary! { "I" => Object::Reference((2, 0)) } };
    // Ten points for each pixel
    let old = one("q 300 0 0 200 0 0 cm /I Do Q", resources, vec![mask, photo]);
    let (new, report) = clean_one(&old, &[at(0, 100.0, 50.0, 150.0, 80.0)]);
    assert!(report.pictures.is_empty());
    let doc = Document::load_mem(&new).unwrap();
    let pictures: Vec<&Stream> = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .filter(|s| s.dict.has(b"Width"))
        .collect();
    assert_eq!(
        pictures.len(),
        2,
        "the picture and its mask, and not the old ones"
    );
    for p in pictures {
        for (i, v) in plain(&doc, p).unwrap().into_iter().enumerate() {
            let (x, y) = (i % 30, i / 30);
            let under = (10..15).contains(&x) && (12..15).contains(&y);
            let was = (i * 37 % 251) as u8;
            assert_eq!(v, if under { 0 } else { was }, "{x} {y}");
        }
    }
}

#[test]
fn a_photo_and_a_small_picture_inside_the_commands() {
    let photo = ::image::RgbImage::from_fn(300, 200, |x, y| {
        ::image::Rgb([(x * 7 % 256) as u8, (y * 11 % 256) as u8, 128])
    });
    let data = image::jpeg(&photo.into()).unwrap();
    let dict = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 300,
    "Height" => 200, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "Filter" => "DCTDecode" };
    let resources = dictionary! { "XObject" => dictionary! { "I" => Object::Reference((1, 0)) } };
    let old = one(
        "q 300 0 0 200 0 0 cm /I Do Q",
        resources,
        vec![Stream::new(dict, data).into()],
    );
    let (new, report) = clean_one(&old, &[at(0, 100.0, 50.0, 180.0, 120.0)]);
    assert!(report.pictures.is_empty());
    let doc = Document::load_mem(&new).unwrap();
    let find = |o: &&Object| o.as_stream().is_ok_and(|s| s.dict.has(b"Width"));
    let new = doc
        .objects
        .values()
        .find(find)
        .unwrap()
        .as_stream()
        .unwrap();
    let new = ::image::load_from_memory(&new.content).unwrap().to_rgb8();
    assert!(new.get_pixel(140, 110).0.iter().all(|v| *v < 4));
    assert!(new.get_pixel(20, 20).0[2] > 90);

    let old = one(
        "q 40 0 0 40 100 100 cm BI /W 4 /H 2 /BPC 8 /CS /G ID abcdEFGH EI Q",
        Dictionary::new(),
        Vec::new(),
    );
    assert!(has(&old, "abcdEFGH"));
    let (new, _) = clean_one(&old, &[at(0, 95.0, 95.0, 145.0, 119.0)]);
    assert!(!has(&new, "FGH") && has(&new, "abcd"));
}

#[test]
fn drawings_notes_fields_and_other_words_for_the_same() {
    let data = "0 0 300 200 re f 100 100 m 110 110 l 120 100 l 130 110 l S \
        10 10 m 290 190 l S \
        /Span << /MCID 4 /ActualText (SECRET) >> BDC BT /F 20 Tf 20 100 Td (Left SECRET right) Tj ET EMC";
    let note = |more: &[(&str, Object)]| {
        let mut d = dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => Object::string_literal("SECRET"),
        "Rect" => vec![100.into(), 100.into(), 120.into(), 110.into()] };
        more.iter().for_each(|(k, v)| d.set(*k, v.clone()));
        Object::Dictionary(d)
    };
    let widget = note(&[
        ("Subtype", "Widget".into()),
        ("Parent", Object::Reference((3, 0))),
    ]);
    let field = Object::Dictionary(dictionary! { "T" => Object::string_literal("name"),
    "V" => Object::string_literal("SECRET"), "Kids" => vec![Object::Reference((2, 0))] });
    let far = vec![1.into(), 1.into(), 5.into(), 5.into()];
    let other = note(&[
        ("Rect", far.into()),
        ("Contents", Object::string_literal("stays")),
    ]);
    let refs = [1, 2, 4].map(|n| Object::Reference((n, 0))).to_vec();
    let more = dictionary! { "Annots" => refs };
    let old = pdf(
        vec![(data, Dictionary::new(), more)],
        vec![note(&[]), widget, field, other],
    );
    let mut doc = Document::load_mem(&old).unwrap();
    let info = doc.add_object(
        dictionary! { "Title" => Object::string_literal("The SECRET plan"),
        "Author" => Object::string_literal("Somebody") },
    );
    doc.trailer.set("Info", info);
    let page = doc.page_iter().next().unwrap();
    let element = doc.add_object(
        dictionary! { "Type" => "StructElem", "S" => "P", "Pg" => page,
        "K" => 4, "Alt" => Object::string_literal("SECRET") },
    );
    let tags = doc.add_object(dictionary! { "Type" => "StructTreeRoot", "K" => element });
    let form = dictionary! { "Fields" => vec![Object::Reference((3, 0))] };
    let root = doc.catalog_mut().unwrap();
    root.set("StructTreeRoot", tags);
    root.set("AcroForm", form);
    let old = Arc::new(save(&mut doc).unwrap());

    let (new, report) = clean_one(&old, &[over()]);
    assert_clean(&old, &new, 0, "SECRET");
    assert_eq!(report.fields, ["name"]);
    assert!(has(&new, "stays") && has(&new, "Somebody"));
    let doc = Document::load_mem(&new).unwrap();
    let data = drawing(&doc, doc.page_iter().next().unwrap()).unwrap().0;
    let data = String::from_utf8_lossy(&data);
    assert!(
        data.contains("0 0 300 200 re") && data.contains("290 190 l"),
        "{data}"
    );
    assert!(
        !data.contains("110 110 l"),
        "the drawing under the box is gone: {data}"
    );
}

#[test]
fn an_older_state_of_the_file_goes_too() {
    let old = one(
        LINE.replace("SECRET", "public").as_str(),
        Dictionary::new(),
        Vec::new(),
    );
    let mut bytes = old.to_vec();
    // As a program leaves it that adds its changes at the end
    let size = Document::load_mem(&old).unwrap().max_id + 1;
    let body = b"<< /Old (SECRET) >>".to_vec();
    let part = crate::engine::pdf_incremental::IncrementalObject {
        obj_num: size,
        gen_num: 0,
        body,
    };
    bytes = crate::engine::pdf_incremental::append_incremental_update(&bytes, &[part]).unwrap();
    let old = Arc::new(bytes);
    let (new, _) = clean_one(&old, &[at(0, 200.0, 150.0, 220.0, 160.0)]);
    assert!(has(&old, "SECRET") && !has(&new, "SECRET"));
    assert_eq!(words(&new, 0), words(&old, 0));
}

#[test]
fn what_cannot_be_taken_apart_becomes_a_picture() {
    // A font whose widths nobody knows
    let font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Unknown" };
    let resources = dictionary! { "Font" => dictionary! { "F" => font } };
    let second = (
        "BT /F 20 Tf 20 100 Td (second) Tj ET",
        Dictionary::new(),
        Dictionary::new(),
    );
    let old = pdf(
        vec![(LINE, resources, Dictionary::new()), second],
        Vec::new(),
    );
    let (new, report) = clean_one(&old, &[over()]);
    assert_eq!(report.pictures, [0]);
    assert!(!has(&new, "SECRET") && !has(&new, "Left") && has(&new, "second"));
    assert!(words(&new, 0).is_empty() && words(&new, 1) == words(&old, 1));
    let file = open(&new).unwrap();
    let picture = render_open_page(&file.pages()[0], 0, 300).unwrap();
    assert_eq!((picture.width(), picture.height()), (300, 200));
    assert!(
        picture.get_pixel(100, 93).0.iter().all(|v| *v < 8),
        "the box"
    );
    let ink = |x: u32, y: u32| (x..x + 30).any(|x| picture.get_pixel(x, y).0[0] < 120);
    assert!(
        ink(20, 95) && !ink(20, 60),
        "the other words are to be seen"
    );
}

mod in_a_notebook {
    use super::*;
    use crate::engine::pdf_io::{
        ExportLayers, export_pdf_layers_to_bytes, import_pdf_file,
        save_linked_pdf_incremental_checked,
    };
    use crate::engine::pdf_ops::{apply_area_redaction, apply_text_redaction};
    use crate::model::archive::{NotebookAssets, decode_notesysnote, encode_notesysnote};
    use crate::model::document::{Notebook, OutlineItem, RedactionBox};
    use crate::model::ink::{Aabb, OcrSpan, PageImage, RgbaColor};

    fn opened(bytes: &[u8]) -> (Notebook, NotebookAssets) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        std::fs::write(&path, bytes).unwrap();
        import_pdf_file(&path, None, "Personal".into()).unwrap()
    }

    fn black() -> RgbaColor {
        RgbaColor::rgb(0, 0, 0)
    }

    #[test]
    fn exported_pdf_edit_removes_source_text_and_does_not_change_duplicate_views() {
        use crate::model::ink::PdfTextOverride;
        let raw = one(LINE, Dictionary::new(), Vec::new());
        let (mut nb, assets) = opened(&raw);
        let original = nb.pages[0].clone();
        let k = 25.4 / 72.0;
        nb.pages[0].pdf_text_overrides.push(PdfTextOverride {
            id: uuid::Uuid::new_v4(),
            rect_mm: [61.0 * k, 82.0 * k, 140.0 * k, 105.0 * k],
            original_text: "SECRET".into(),
            replacement_text: "NEW".into(),
            font_size_pt: 16.,
            bold: false,
            italic: false,
            color: black(),
            bg_color: RgbaColor::rgb(255, 255, 255),
            layer_id: None,
        });
        for turns in 0..4 {
            let mut turned = nb.clone();
            (0..turns).for_each(|_| turned.pages[0].rotate_90());
            let result = Arc::new(
                export_pdf_layers_to_bytes(&turned, &assets, &[0], ExportLayers::default())
                    .unwrap(),
            );
            assert!(!has(&result, "SECRET"), "original bytes on turn {turns}");
            assert!(has(&result, "NEW"), "replacement bytes on turn {turns}");
            for keep in ["Left", "right", "below"] {
                assert!(has(&result, keep));
            }
        }
        // A duplicated notebook view of the identical source sheet must remain independent.
        let mut duplicate = original;
        duplicate.id = uuid::Uuid::new_v4();
        nb.pages.push(duplicate);
        let result = Arc::new(
            export_pdf_layers_to_bytes(&nb, &assets, &[0, 1], ExportLayers::default()).unwrap(),
        );
        let first = words(&result, 0);
        let second = words(&result, 1);
        assert!(!first.iter().any(|w| w.0.contains("SECRET")));
        assert!(second.iter().any(|w| w.0.contains("SECRET")));
        assert!(
            has(&assets.files["source.pdf"], "SECRET"),
            "undo keeps the original"
        );
        let without_edits = Arc::new(
            export_pdf_layers_to_bytes(
                &nb,
                &assets,
                &[0],
                ExportLayers {
                    annotations: false,
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        assert!(has(&without_edits, "SECRET"));
    }

    #[test]
    fn failed_redaction_cannot_be_exported_as_an_applied_mark() {
        let old = pdf(
            vec![(LINE, Dictionary::new(), Dictionary::new())],
            Vec::new(),
        );
        let (mut nb, mut assets) = opened(&old);
        nb.pages[0].redactions.push(RedactionBox::default());
        assert!(encode_notesysnote(&nb, &NotebookAssets::default()).is_err());
        assets
            .files
            .insert("source.pdf".into(), b"invalid pdf".to_vec());
        assert!(encode_notesysnote(&nb, &assets).is_err());
        assert!(export_pdf_layers_to_bytes(&nb, &assets, &[0], ExportLayers::default()).is_err());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("local.notesysnote");
        crate::model::archive::save_notes_archive_incremental(&file, &nb, &assets.files, None)
            .unwrap();
        let (saved, saved_assets) = decode_notesysnote(&std::fs::read(file).unwrap()).unwrap();
        assert!(!saved.pages[0].redactions[0].applied);
        assert!(encode_notesysnote(&saved, &saved_assets).is_err());
        assert!(
            export_pdf_layers_to_bytes(&saved, &saved_assets, &[0], ExportLayers::default())
                .is_err()
        );
        assert!(nb.pages[0].redactions[0].applied);
    }

    #[test]
    fn found_words_leave_the_export_and_the_saved_notebook() {
        let old = pdf(
            vec![
                (LINE, Dictionary::new(), Dictionary::new()),
                (
                    "BT /F 12 Tf 20 100 Td (other page) Tj ET",
                    Dictionary::new(),
                    Dictionary::new(),
                ),
            ],
            Vec::new(),
        );
        for turns in 0..4 {
            let (mut nb, assets) = opened(&old);
            nb.outline.push(OutlineItem {
                title: "About SECRET".into(),
                page_index: 0,
                children: Vec::new(),
            });
            (0..turns).for_each(|_| nb.pages[0].rotate_90());
            let found = find(&nb, &assets.files, "secret");
            assert_eq!((found.len(), found[0].1.len()), (1, 1));
            assert_eq!(apply_text_redaction(&mut nb, &found, black(), "GONE"), 1);
            if turns == 0 {
                let left: Vec<&str> = nb.pages[0]
                    .pdf_text_spans
                    .iter()
                    .map(|s| s.text.trim())
                    .collect();
                assert_eq!(left, ["Left", "right", "below"]);
            }
            let layers = ExportLayers {
                searchable_ink: true,
                ..Default::default()
            };
            let out = export_pdf_layers_to_bytes(&nb, &assets, &[0, 1], layers).unwrap();
            assert!(!has(&out, "SECRET"), "{turns} turns");
            for word in ["Left ", " right", "below", "other page", "GONE"] {
                assert!(has(&out, word), "{word}");
            }
            // The label that earlier versions wrote by themselves, and none at all
            for label in ["REDACTED", ""] {
                let mut nb = nb.clone();
                nb.pages[0].redactions[0].overlay_text = label.into();
                let out = export_pdf_layers_to_bytes(&nb, &assets, &[0], layers).unwrap();
                assert!(!has(&out, "REDACTED") && !has(&out, "GONE"));
            }
            if turns == 0 {
                let new = Arc::new(out);
                let place = |b: &Arc<Vec<u8>>, w: &str| {
                    let all = words(b, 0);
                    let w = all.iter().find(|a| a.0 == w).unwrap().clone();
                    (w.1, w.2)
                };
                for w in ["Left", "right", "below"] {
                    let (a, b) = (place(&old, w), place(&new, w));
                    assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{w}");
                }
            }
            // Without the notes the box is part of the page.
            let bare = ExportLayers {
                annotations: false,
                ..Default::default()
            };
            let out = export_pdf_layers_to_bytes(&nb, &assets, &[0], bare).unwrap();
            assert!(!has(&out, "SECRET"));

            let saved = encode_notesysnote(&nb, &assets).unwrap();
            let (nb, assets) = decode_notesysnote(&saved).unwrap();
            assert!(!has(&assets.files["source.pdf"], "SECRET"));
            assert!(!serde_json::to_string(&nb).unwrap().contains("SECRET"));
            // The copy of the PDF, which only adds to the file
            let dir = tempfile::tempdir().unwrap();
            let copy = dir.path().join("copy.pdf");
            let file = &assets.files["source.pdf"];
            save_linked_pdf_incremental_checked(&copy, file, "note", None).unwrap();
            let copy = std::fs::read(&copy).unwrap();
            assert!(!copy.windows(6).any(|w| w == b"SECRET"));
        }
    }

    #[test]
    fn scans_and_what_was_read_from_them() {
        let picture = ::image::RgbImage::from_fn(100, 100, |x, y| {
            ::image::Rgb([(x * 2) as u8, (y * 2) as u8, 77])
        });
        let bytes = notebook_png(&picture.into());
        let old = one("", Dictionary::new(), Vec::new());
        let (mut nb, mut assets) = opened(&old);
        for name in ["scan.png", "paper.png"] {
            assets.files.insert(name.into(), bytes.clone());
        }
        let page = &mut nb.pages[0];
        page.pdf_page_index = None;
        (page.width_mm, page.height_mm) = (100.0, 100.0);
        page.background_asset = Some("paper.png".into());
        page.images.push(PageImage {
            asset_name: "scan.png".into(),
            x: 20.0,
            y: 20.0,
            width: 50.0,
            height: 50.0,
            rotation_deg: 90.0,
            ocr_text: Some("SECRET".into()),
            ..Default::default()
        });
        page.ocr_spans.push(OcrSpan {
            text: "SECRET".into(),
            bounds: Aabb::from_rect(20.0, 20.0, 10.0, 5.0),
            confidence: 1.0,
        });
        // As in a notebook of an earlier version, where only the box was kept
        page.redactions.push(RedactionBox {
            rect_mm: [20.0, 20.0, 30.0, 40.0],
            fill_color: RgbaColor::rgb(200, 0, 0),
            applied: true,
            ..Default::default()
        });
        let layers = ExportLayers {
            searchable_ink: true,
            ..Default::default()
        };
        let out = export_pdf_layers_to_bytes(&nb, &assets, &[0], layers).unwrap();
        assert!(!has(&out, "SECRET"));
        let saved = encode_notesysnote(&nb, &assets).unwrap();
        let (nb, assets) = decode_notesysnote(&saved).unwrap();
        assert!(!serde_json::to_string(&nb).unwrap().contains("SECRET"));
        let red = |name: &str| {
            let p = ::image::load_from_memory(&assets.files[name])
                .unwrap()
                .to_rgb8();
            let red: Vec<_> = p
                .enumerate_pixels()
                .filter(|p| p.2.0 == [200, 0, 0])
                .collect();
            let xs = red.iter().map(|p| p.0);
            let ys = red.iter().map(|p| p.1);
            (xs.clone().min(), xs.max(), ys.clone().min(), ys.max())
        };
        let r = |a, b, c, d| (Some(a), Some(b), Some(c), Some(d));
        assert_eq!(red("paper.png"), r(20, 29, 20, 39));
        // Turned to the right, the left side of the page is the bottom of the picture.
        assert_eq!(red("scan.png"), r(0, 39, 80, 99));
    }

    fn notebook_png(p: &::image::DynamicImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        p.write_to(&mut out, ::image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn asking_again_gives_the_same_file_and_the_first_one_is_not_changed() {
        let old = one(LINE, Dictionary::new(), Vec::new());
        let (mut nb, assets) = opened(&old);
        let k = 25.4 / 72.0;
        let rect = [61.0 * k, 82.0 * k, 140.0 * k, 105.0 * k];
        apply_area_redaction(&mut nb.pages[0], rect, black(), "");
        let marks = marks_of(&nb);
        let first = clean(&marks, &assets.files);
        let second = clean(&marks, &assets.files);
        let of = |c: &[Cleaned]| Arc::clone(&c[0].result.as_ref().unwrap().0);
        assert!(Arc::ptr_eq(&of(&first), &of(&second)));
        assert!(has(&assets.files["source.pdf"], "SECRET"), "undo needs it");
        assert!(safe(&opened(&old).0, &assets.files).unwrap().is_none());
    }
}
