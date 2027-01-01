use super::*;
#[test]
fn imported_vector_graphics_links_and_outline_survive_range_export() {
    let dir = tempfile::tempdir().unwrap();
    let raw = dir.path().join("source.pdf");
    let result = dir.path().join("annotated.pdf");
    let mut doc = Document::with_version("1.4");
    let pages = doc.new_object_id();
    let p1 = doc.new_object_id();
    let p2 = doc.new_object_id();
    let stream = doc.add_object(Stream::new(
        Dictionary::new(),
        b"1 0 0 rg 25 25 50 50 re f".to_vec(),
    ));
    let annotation=doc.add_object(dictionary!{"Subtype"=>"Link","Rect"=>vec![25.into(),25.into(),75.into(),75.into()],"Dest"=>Object::string_literal("last")});
    doc.objects.insert(p1,dictionary!{"Type"=>"Page","Parent"=>pages,"Contents"=>stream,"Annots"=>vec![annotation.into()]}.into());
    doc.objects.insert(
        p2,
        dictionary! {"Type"=>"Page","Parent"=>pages,"Contents"=>stream}.into(),
    );
    doc.objects.insert(pages,dictionary!{"Type"=>"Pages","Kids"=>vec![p1.into(),p2.into()],"Count"=>2,"MediaBox"=>vec![10.into(),15.into(),110.into(),115.into()]}.into());
    let dests=doc.add_object(dictionary!{"Names"=>vec![Object::string_literal("last"),Object::Array(vec![p2.into(),Object::Name(b"Fit".to_vec())])]});
    let root = doc.add_object(
        dictionary! {"Type"=>"Catalog","Pages"=>pages,"Names"=>dictionary!{"Dests"=>dests}},
    );
    doc.trailer.set("Root", root);
    doc.save(&raw).unwrap();
    let (mut nb, assets) = import_pdf_file(&raw, None, "Test".into()).unwrap();
    assert!((nb.pages[0].width_mm - 100. * MM_PER_PT).abs() < 0.001);
    nb.outline.push(OutlineItem {
        title: "Diagram".into(),
        page_index: 0,
        children: vec![],
    });
    export_notebook_to_pdf(&result, &nb, &assets, &[1, 0]).unwrap();
    let (reopened, _) = import_pdf_file(&result, None, "Test".into()).unwrap();
    assert_eq!(reopened.pages[1].pdf_links[0].target_page_index, Some(0));
    assert_eq!(reopened.outline[0].page_index, 1);
    let pdf =
        hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(fs::read(result).unwrap())).unwrap();
    let pix = hayro::render(
        &pdf.pages()[1],
        &hayro::RenderCache::new(),
        &Default::default(),
        &Default::default(),
    );
    let red = pix
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 220 && p[1] < 20 && p[2] < 20)
        .count();
    assert!(
        red > 2300 && red < 2700,
        "source vector rectangle occupied {red} pixels"
    );
}

#[test]
fn fills_dashes_turned_pictures_and_layer_steps_reach_the_pdf() {
    use crate::model::ink::{DashStyle, PageImage, PenTool, RgbaColor, Stroke, StrokeSample};
    let mut nb = Notebook::new(
        "Fill",
        None,
        crate::model::document::CoverStyle::Navy,
        crate::model::document::PaperSize::Custom,
        crate::model::document::PaperTemplate::Blank,
        crate::model::document::PaperTheme::White,
    );
    let page = &mut nb.pages[0];
    (page.width_mm, page.height_mm) = (100.0, 100.0);
    let stroke = |points: &[(f32, f32)]| {
        let samples = points
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| StrokeSample {
                x,
                y,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i as u64 * 20,
                twist: 0.0,
            })
            .collect();
        Stroke::new(PenTool::Fineliner, RgbaColor::rgb(255, 0, 0), 1.0, samples)
    };
    let mut ring = stroke(&[
        (10.0, 10.0),
        (40.0, 10.0),
        (40.0, 40.0),
        (10.0, 40.0),
        (10.0, 10.0),
    ]);
    ring.fill = 128;
    let line: Vec<(f32, f32)> = (0..=60).map(|i| (20.0 + i as f32, 90.0)).collect();
    let mut dashed = stroke(&line);
    dashed.dash = DashStyle::Dashed;
    page.strokes = vec![ring, dashed];
    let front = crate::model::layers::DocLayer::new("Front");
    page.images.push(PageImage {
        asset_name: "p.png".into(),
        x: 60.0,
        y: 25.0,
        width: 30.0,
        height: 4.0,
        rotation_deg: 90.0,
        layer_id: Some(front.id),
        ..Default::default()
    });
    nb.layers.push(front);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(30, 4, image::Rgb([0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut assets = NotebookAssets::default();
    assets.files.insert("p.png".into(), png.into_inner());

    let rgb = render_page_rgb(&nb, &assets, 0, 1000, ExportLayers::default()).unwrap();
    let at = |x: f32, y: f32| rgb.get_pixel((x * 10.0) as u32, (y * 10.0) as u32).0;
    let [r, g, b] = at(25.0, 25.0);
    assert!(
        r > 240 && (100..160).contains(&g) && g.abs_diff(b) < 4,
        "half filled: {r} {g} {b}"
    );
    let gaps = (20..80)
        .filter(|&x| at(x as f32 + 0.5, 90.0)[1] > 200)
        .count();
    assert!((6..45).contains(&gaps), "{gaps} of 60 mm are gaps");
    assert!(at(75.0, 15.0)[0] < 40, "the picture stands upright");
    assert!(at(63.0, 27.0)[0] > 240, "and no longer lies flat");

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("steps.pdf");
    let layers = ExportLayers {
        reveal_layers: true,
        ..Default::default()
    };
    export_pdf_layers(&out, &nb, &assets, &[0], layers).unwrap();
    let pdf = lopdf::Document::load(&out).unwrap();
    assert_eq!(pdf.get_pages().len(), 2);
    let steps = crate::model::layers::reveal_by_layer(&nb, &[0]);
    assert!(steps.pages[0].images.is_empty() && steps.pages[0].strokes.len() == 2);
    assert!(steps.pages[1].images.len() == 1 && steps.pages[1].strokes.len() == 2);

    let svg = crate::engine::svg_io::notebook_page_to_svg(&nb, &assets, 0).unwrap();
    assert!(svg.contains("data:image/png;base64,") && svg.contains("rotate(90"));
}

#[test]
fn an_outline_that_leads_back_into_itself_is_read_once() {
    let mut doc = crate::engine::pdf_files::tests::sample("a.pdf", 1)
        .doc
        .clone();
    let ids: Vec<ObjectId> = (0..60).map(|_| doc.new_object_id()).collect();
    let to = |i: usize| ids[i % ids.len()];
    for (i, id) in ids.iter().enumerate() {
        let entry = dictionary! {
            "Title" => Object::string_literal("x"), "First" => to(i * 7 + 1), "Next" => to(i + 1),
        };
        doc.objects.insert(*id, entry.into());
    }
    let top = doc.add_object(dictionary! { "First" => ids[0] });
    let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    doc.get_dictionary_mut(root).unwrap().set("Outlines", top);
    let outline = import::extract_pdf_outline(&doc, &BTreeMap::new(), &BTreeMap::new());
    fn count(items: &[OutlineItem]) -> usize {
        items.iter().map(|i| 1 + count(&i.children)).sum()
    }
    assert_eq!(count(&outline), 60);
}

#[test]
fn review_comments_export_as_standard_pdf_annotation_threads() {
    use crate::model::ink::{AnnotationReply, TextMarkup, TextMarkupKind};
    let mut nb = Notebook::new(
        "Review",
        None,
        CoverStyle::Navy,
        PaperSize::Custom,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    let now = chrono::Utc::now();
    nb.pages[0].text_markups.push(TextMarkup {
        id: uuid::Uuid::new_v4(),
        kind: TextMarkupKind::Highlight,
        quads_mm: vec![[10., 20., 30., 25.]],
        color: RgbaColor::rgb(255, 220, 30),
        opacity: 0.4,
        text_excerpt: "sample".into(),
        note: "Überprüfen".into(),
        author: "Reviewer".into(),
        created_at: now,
        replies: vec![AnnotationReply {
            id: uuid::Uuid::new_v4(),
            author: "Author".into(),
            body: "已確認".into(),
            created_at: now,
        }],
        layer_id: None,
        custom_fields: Default::default(),
    });
    let assets = NotebookAssets::default();
    let bytes = export_pdf_layers_to_bytes(&nb, &assets, &[0], ExportLayers::default()).unwrap();
    let doc = Document::load_mem(&bytes).unwrap();
    let page = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
    let annots = page.get(b"Annots").unwrap().as_array().unwrap();
    assert_eq!(annots.len(), 2);
    let parent = annots[0].as_reference().unwrap();
    let mark = doc.get_dictionary(parent).unwrap();
    assert_eq!(
        mark.get(b"Subtype").unwrap().as_name().unwrap(),
        b"Highlight"
    );
    assert_eq!(
        mark.get(b"QuadPoints").unwrap().as_array().unwrap().len(),
        8
    );
    let reply = doc
        .get_dictionary(annots[1].as_reference().unwrap())
        .unwrap();
    assert_eq!(reply.get(b"IRT").unwrap().as_reference().unwrap(), parent);
    assert_eq!(
        crate::engine::pdf_files::text(reply.get(b"Contents").unwrap()),
        "已確認"
    );
    let bytes = export_pdf_layers_to_bytes(
        &nb,
        &assets,
        &[0],
        ExportLayers {
            annotations: false,
            ..Default::default()
        },
    )
    .unwrap();
    let doc = Document::load_mem(&bytes).unwrap();
    assert!(
        doc.get_dictionary(doc.get_pages()[&1])
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn text_replacement_is_exported_and_respects_annotation_toggle() {
    use crate::model::ink::PdfTextOverride;
    let mut nb = Notebook::new(
        "Edit",
        None,
        CoverStyle::Navy,
        PaperSize::Custom,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    nb.pages[0].pdf_text_overrides.push(PdfTextOverride {
        id: uuid::Uuid::new_v4(),
        rect_mm: [10., 10., 100., 35.],
        original_text: "original".into(),
        replacement_text: "Updated text".into(),
        font_size_pt: 12.,
        bold: false,
        italic: false,
        color: RgbaColor::rgb(0, 0, 0),
        bg_color: RgbaColor::rgb(255, 255, 255),
        layer_id: None,
    });
    let contains = |annotations| {
        let bytes = export_pdf_layers_to_bytes(
            &nb,
            &NotebookAssets::default(),
            &[0],
            ExportLayers {
                annotations,
                ..Default::default()
            },
        )
        .unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let content = doc.get_page_content(doc.get_pages()[&1]);
        let encoded: Vec<u8> = "Updated text"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        Content::decode(&content)
            .unwrap()
            .operations
            .iter()
            .any(|op| {
                op.operator == "Tj"
                    && op.operands.first().and_then(|o| o.as_str().ok()) == Some(encoded.as_slice())
            })
    };
    assert!(contains(true));
    assert!(!contains(false));
}

#[test]
fn exported_pdf_annotations_replies_and_review_status_round_trip_on_import() {
    use crate::model::ink::{
        AnnotationReply, CommentEntry, StickyNote, TextMarkup, TextMarkupKind,
    };
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("reviewed.pdf");
    let mut nb = Notebook::new(
        "Review",
        None,
        CoverStyle::NoCover,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    let mark_id = uuid::Uuid::new_v4();
    let reply_id = uuid::Uuid::new_v4();
    let note_id = uuid::Uuid::new_v4();
    let mut custom = std::collections::HashMap::new();
    custom.insert("ReviewStatus".to_owned(), "Accepted".to_owned());
    nb.pages[0].text_markups.push(TextMarkup {
        id: mark_id,
        kind: TextMarkupKind::Highlight,
        quads_mm: vec![[20.0, 30.0, 80.0, 36.0]],
        color: RgbaColor::rgb(255, 230, 80),
        opacity: 0.6,
        text_excerpt: "sample".into(),
        note: "Check phrasing".into(),
        author: "Alice".into(),
        created_at: chrono::Utc::now(),
        replies: vec![AnnotationReply {
            id: reply_id,
            author: "Bob".into(),
            body: "Updated draft".into(),
            created_at: chrono::Utc::now(),
        }],
        layer_id: None,
        custom_fields: custom,
    });
    nb.pages[0].sticky_notes.push(StickyNote {
        id: note_id,
        x: 30.0,
        y: 60.0,
        width: 54.0,
        height: 44.0,
        color: RgbaColor::rgb(255, 240, 140),
        title: "Summary".into(),
        text: "Follow up next week".into(),
        collapsed: false,
        comments: vec![CommentEntry {
            id: uuid::Uuid::new_v4(),
            author: "Carol".into(),
            body: "On my list".into(),
            timestamp: chrono::Utc::now().to_rfc3339(),
        }],
        strokes: Vec::new(),
        layer_id: None,
        locked: false,
    });

    export_notebook_to_pdf(&out, &nb, &NotebookAssets::default(), &[0]).unwrap();
    let (reopened, _) = import_pdf_file(&out, None, "Test".into()).unwrap();
    assert_eq!(reopened.pages[0].text_markups.len(), 1);
    let back = &reopened.pages[0].text_markups[0];
    assert_eq!(back.id, mark_id);
    assert_eq!(back.author, "Alice");
    assert_eq!(back.note, "Check phrasing");
    assert_eq!(
        back.custom_fields.get("ReviewStatus").map(String::as_str),
        Some("Accepted")
    );
    assert_eq!(back.replies.len(), 1);
    assert_eq!(back.replies[0].author, "Bob");
    assert_eq!(back.replies[0].body, "Updated draft");

    assert_eq!(reopened.pages[0].sticky_notes.len(), 1);
    let sn = &reopened.pages[0].sticky_notes[0];
    assert_eq!(sn.id, note_id);
    assert_eq!(sn.title, "Summary");
    assert_eq!(sn.text, "Follow up next week");
    assert_eq!(sn.comments.len(), 1);
    assert_eq!(sn.comments[0].author, "Carol");
    assert_eq!(sn.comments[0].body, "On my list");
}

#[test]
fn save_copy_of_pdf_preserves_notes_highlights_replies_ink_and_redactions() {
    use crate::model::document::RedactionBox;
    use crate::model::ink::{
        AnnotationReply, PenTool, StickyNote, StrokeSample, TextMarkup, TextMarkupKind,
    };
    let mut nb = Notebook::new(
        "FullCopy",
        None,
        CoverStyle::NoCover,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    let samples = vec![
        StrokeSample {
            x: 15.0,
            y: 15.0,
            pressure: 0.6,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: 0,
            twist: 0.0,
        },
        StrokeSample {
            x: 45.0,
            y: 25.0,
            pressure: 0.6,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: 20,
            twist: 0.0,
        },
    ];
    nb.pages[0].strokes.push(Stroke::new(
        PenTool::Fineliner,
        RgbaColor::rgb(20, 40, 200),
        0.8,
        samples,
    ));
    nb.pages[0].text_markups.push(TextMarkup {
        id: uuid::Uuid::new_v4(),
        kind: TextMarkupKind::Underline,
        quads_mm: vec![[20.0, 40.0, 90.0, 45.0]],
        color: RgbaColor::rgb(0, 140, 255),
        opacity: 0.85,
        text_excerpt: "kept".into(),
        note: "Kept in copy".into(),
        author: "Reviewer".into(),
        created_at: chrono::Utc::now(),
        replies: vec![AnnotationReply {
            id: uuid::Uuid::new_v4(),
            author: "Author".into(),
            body: "Acknowledged".into(),
            created_at: chrono::Utc::now(),
        }],
        layer_id: None,
        custom_fields: std::collections::HashMap::new(),
    });
    nb.pages[0].sticky_notes.push(StickyNote {
        text: "Visible sticky".into(),
        x: 25.0,
        y: 55.0,
        height: 30.0,
        ..Default::default()
    });
    nb.pages[0].redactions.push(RedactionBox {
        id: uuid::Uuid::new_v4(),
        rect_mm: [20.0, 120.0, 80.0, 135.0],
        overlay_text: String::new(),
        applied: true,
        fill_color: RgbaColor::rgb(0, 0, 0),
    });
    nb.pages[0].sticky_notes.push(StickyNote {
        text: "Secret under redaction".into(),
        x: 22.0,
        y: 122.0,
        width: 40.0,
        height: 10.0,
        ..Default::default()
    });

    let all: Vec<usize> = (0..nb.pages.len()).collect();
    let bytes = export_pdf_layers_to_bytes(
        &nb,
        &NotebookAssets::default(),
        &all,
        ExportLayers::default(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copy.pdf");
    crate::engine::atomic_save::write_atomic_checked(&path, &bytes, None).unwrap();
    let (reopened, _) = import_pdf_file(&path, None, "Test".into()).unwrap();
    assert_eq!(reopened.pages[0].text_markups.len(), 1);
    assert_eq!(reopened.pages[0].text_markups[0].note, "Kept in copy");
    assert_eq!(reopened.pages[0].text_markups[0].replies.len(), 1);
    assert!(
        reopened.pages[0]
            .sticky_notes
            .iter()
            .any(|n| n.text == "Visible sticky")
    );
    assert!(
        !reopened.pages[0]
            .sticky_notes
            .iter()
            .any(|n| n.text == "Secret under redaction")
    );
}

#[test]
fn pdf_text_override_backward_compat_and_styled_multiline_export() {
    use crate::model::ink::PdfTextOverride;
    let legacy_json = format!(
        r#"{{"id":"{}","rect_mm":[10.0,10.0,90.0,35.0],"original_text":"old","replacement_text":"Line 1\nLine 2","font_size_pt":12.0,"color":{{"r":0,"g":0,"b":0,"a":255}},"bg_color":{{"r":255,"g":255,"b":255,"a":255}}}}"#,
        uuid::Uuid::new_v4()
    );
    let mut ov: PdfTextOverride = serde_json::from_str(&legacy_json).unwrap();
    assert!(!ov.bold && !ov.italic);
    ov.bold = true;
    ov.italic = true;
    ov.color = RgbaColor::rgb(20, 60, 140);

    let mut nb = Notebook::new(
        "StyledEdit",
        None,
        CoverStyle::NoCover,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    nb.pages[0].pdf_text_overrides.push(ov);
    let bytes = export_pdf_layers_to_bytes(
        &nb,
        &NotebookAssets::default(),
        &[0],
        ExportLayers::default(),
    )
    .unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let doc = Document::load_mem(&bytes).unwrap();
    assert_eq!(doc.get_pages().len(), 1);
}

#[test]
fn protected_pdf_import_keeps_original_and_stores_drawable_copy() {
    use crate::engine::pdf_encrypt::{Allowed, protect};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("locked.pdf");
    let mut doc = Document::with_version("1.4");
    let pages = doc.new_object_id();
    let stream = doc.add_object(Stream::new(
        Dictionary::new(),
        b"1 0 0 rg 25 25 50 50 re f".to_vec(),
    ));
    let page = doc.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>stream, "MediaBox"=>vec![0.into(),0.into(),100.into(),100.into()]});
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages", "Kids"=>vec![page.into()], "Count"=>1}.into(),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut plain = Vec::new();
    doc.save_to(&mut plain).unwrap();
    let encrypted = protect(
        &plain,
        "secret",
        None,
        Allowed {
            print: true,
            copy: true,
            change: true,
        },
    )
    .unwrap();
    fs::write(&path, &encrypted).unwrap();
    for password in [None, Some("incorrect")] {
        let err = import_pdf_file_with_progress_and_password(
            &path,
            password,
            None,
            "Test".into(),
            |_, _| {},
        )
        .expect_err("password required");
        assert!(err.ends_with(crate::engine::pdf_files::LOCKED), "{err}");
    }
    let (notebook, assets) = import_pdf_file_with_progress_and_password(
        &path,
        Some("secret"),
        None,
        "Test".into(),
        |_, _| {},
    )
    .unwrap();
    assert_eq!(notebook.pages.len(), 1);
    let stored = assets.files.get("source.pdf").unwrap();
    let source = crate::engine::pdf_files::Source::open("copy.pdf", stored.clone()).unwrap();
    assert_eq!(source.page_count(), 1);
    let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(stored.clone())).unwrap();
    assert_eq!(pdf.pages().len(), 1);
    assert_eq!(fs::read(&path).unwrap(), encrypted);
}
