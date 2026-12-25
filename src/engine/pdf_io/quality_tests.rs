use super::*;

fn noisy(w: u32, h: u32, alpha: u8) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([
            (x * 7 % 256) as u8,
            (y * 13 % 256) as u8,
            ((x + y) * 3 % 256) as u8,
            alpha,
        ])
    })
}

#[test]
fn original_keeps_pixels_and_dimensions() {
    let (w, h, _, jpeg) = squeeze_image(noisy(300, 200, 255), PdfQuality::Original);
    assert_eq!((w, h), (300, 200));
    assert!(jpeg.is_none());
}

#[test]
fn smaller_presets_shrink_big_pictures_and_save_bytes() {
    let big = noisy(3000, 2000, 255);
    let (bw, bh, _, bj) = squeeze_image(big.clone(), PdfQuality::Balanced);
    let (sw, sh, _, sj) = squeeze_image(big, PdfQuality::Small);
    assert_eq!((bw, bh), (2000, 1333));
    assert_eq!((sw, sh), (1200, 800));
    let (bj, sj) = (bj.expect("balanced jpeg"), sj.expect("small jpeg"));
    assert!(
        sj.len() < bj.len(),
        "smallest is smaller: {} vs {}",
        sj.len(),
        bj.len()
    );
    assert!(bj.len() < 3000 * 2000 * 3 / 3, "far below the raw RGB size");
}

#[test]
fn transparent_pictures_keep_their_alpha_instead_of_becoming_jpeg() {
    let (w, h, img, jpeg) = squeeze_image(noisy(400, 400, 120), PdfQuality::Small);
    assert_eq!((w, h), (400, 400));
    assert!(jpeg.is_none());
    assert_eq!(img.get_pixel(3, 3)[3], 120);
}

#[test]
fn pdf_ocg_layers_and_measurements_round_trip() {
    use crate::model::layers::create_layer;
    use crate::model::measurements::{Measurement, MeasurementKind};

    let mut nb = Notebook::new(
        "OCG",
        None,
        crate::model::document::CoverStyle::ALL[0],
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    let l1 = create_layer(&mut nb, "Markup Layer", true);
    let l2 = create_layer(&mut nb, "Hidden Notes", false);
    nb.layers[1].visible = false;

    let mut m = Measurement::new(
        MeasurementKind::LinearLength,
        vec![(10.0, 20.0), (50.0, 20.0)],
        crate::model::ink::RgbaColor::rgb(200, 40, 40),
    );
    m.layer_id = Some(l1);
    nb.pages[0].measurements.push(m);

    let mut sh = VectorShape::simple(
        crate::model::ink::ShapeKind::Rectangle,
        vec![(20.0, 40.0), (60.0, 80.0)],
        crate::model::ink::RgbaColor::rgb(0, 0, 200),
        None,
        0.5,
    );
    sh.layer_id = Some(l2);
    nb.pages[0].shapes.push(sh);

    let dir = tempfile::tempdir().unwrap();
    let pdf_path = dir.path().join("layered.pdf");
    export_notebook_to_pdf(&pdf_path, &nb, &NotebookAssets::default(), &[0]).unwrap();

    let raw = std::fs::read(&pdf_path).unwrap();
    let ldoc = lopdf::Document::load_mem(&raw).unwrap();
    assert!(ldoc.catalog().unwrap().get(b"OCProperties").is_ok());
    let p0 = ldoc.get_pages()[&1];
    let content_bytes = ldoc.get_page_content(p0).unwrap();
    let content_text = String::from_utf8_lossy(&content_bytes);
    assert!(content_text.contains("/OC0 BDC"));
    assert!(content_text.contains("/OC1 BDC"));

    let (reimported, _) = import_pdf_file(&pdf_path, None, "OCG".into()).unwrap();
    assert_eq!(reimported.layers.len(), 2);
    assert_eq!(reimported.layers[0].name, "Markup Layer");
    assert!(reimported.layers[0].visible);
    assert_eq!(reimported.layers[1].name, "Hidden Notes");
    assert!(!reimported.layers[1].visible);
}

#[test]
fn winansi_encoding_preserves_german_and_euro() {
    let encoded = encode_winansi("Übung € (Café)");
    assert!(encoded.contains(&0xDC)); // Ü
    assert!(encoded.contains(&0x80)); // €
    assert!(encoded.contains(&0xE9)); // é
}
