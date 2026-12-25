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
