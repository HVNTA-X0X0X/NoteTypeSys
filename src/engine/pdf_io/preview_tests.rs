use super::*;
use crate::model::document::{Notebook, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{PenTool, RgbaColor, Stroke, StrokeSample};

fn notebook(template: PaperTemplate) -> Notebook {
    let mut nb = Notebook::new(
        "Preview",
        None,
        crate::model::document::CoverStyle::ALL[0],
        PaperSize::A4,
        template,
        PaperTheme::White,
    );
    let samples: Vec<StrokeSample> = (0..40)
        .map(|i| StrokeSample {
            x: 40.0 + i as f32 * 3.0,
            y: 120.0,
            pressure: 0.7,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: i * 8,
            twist: 0.0,
        })
        .collect();
    nb.pages[0].strokes.push(Stroke::new(
        PenTool::BallpointPen,
        RgbaColor::rgb(0, 0, 0),
        1.2,
        samples,
    ));
    nb
}

#[test]
fn text_without_a_colour_of_its_own_stays_black() {
    use lopdf::{Dictionary, Object, dictionary};
    let mut src = lopdf::Document::with_version("1.4");
    let content = src.add_object(lopdf::Stream::new(
        Dictionary::new(),
        b"50 50 100 100 re f".to_vec(),
    ));
    let pages = src.new_object_id();
    let page = src.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
    });
    src.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }),
    );
    let root = src.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    src.trailer.set("Root", root);
    let mut bytes = Vec::new();
    src.save_to(&mut bytes).unwrap();
    let mut nb = notebook(PaperTemplate::Blank);
    nb.pages[0].strokes.clear();
    nb.pages[0].pdf_page_index = Some(0);
    nb.pages[0].pdf_asset = Some("a.pdf".into());
    let mut assets = NotebookAssets::default();
    assets.files.insert("a.pdf".into(), bytes);
    let rgb = render_page_rgb(&nb, &assets, 0, 600, ExportLayers::default()).unwrap();
    let dark = rgb.pixels().filter(|p| p.0[0] < 40).count();
    assert!(dark > 5000, "{dark} dark pixels");
}

fn decode(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory(png).unwrap().to_rgba8()
}

#[test]
fn preview_is_high_resolution_and_shows_ink() {
    let nb = notebook(PaperTemplate::Blank);
    let png = render_page_preview_png(&nb, &NotebookAssets::default(), 0, 360).unwrap();
    let img = decode(&png);
    assert_eq!(img.width(), 360);
    assert!(
        (img.height() as f32 - 360.0 * 297.0 / 210.0).abs() < 3.0,
        "A4 aspect, got {}",
        img.height()
    );
    // The stroke is at y = 120 mm of 297 mm.
    let y = (120.0 / 297.0 * img.height() as f32) as u32;
    let dark = (0..img.width())
        .filter(|&x| img.get_pixel(x, y)[0] < 80)
        .count();
    assert!(dark > 100, "ink row has {dark} dark pixels");
    // Everything away from the ink is paper white.
    assert_eq!(img.get_pixel(5, 5).0, [255, 255, 255, 255]);
}

#[test]
fn export_layers_hide_ink_and_paper_independently() {
    let nb = notebook(PaperTemplate::RuledNarrow);
    let assets = NotebookAssets::default();
    let marks = |background, annotations| {
        let image = decode(
            &render_page_png(
                &nb,
                &assets,
                0,
                280,
                ExportLayers {
                    background,
                    annotations,
                    searchable_ink: false,
                    quality: PdfQuality::Original,
                    reveal_layers: false,
                },
            )
            .unwrap(),
        );
        image.pixels().filter(|p| p[0] < 245).count()
    };
    assert_eq!(marks(false, false), 0);
    assert!(marks(false, true) > 50);
    assert!(marks(true, false) > 50);
    assert_eq!(nb.pages[0].strokes.len(), 1);
}

#[test]
fn preview_reflects_the_template() {
    let blank = decode(
        &render_page_preview_png(
            &notebook(PaperTemplate::Blank),
            &NotebookAssets::default(),
            0,
            240,
        )
        .unwrap(),
    );
    let ruled = decode(
        &render_page_preview_png(
            &notebook(PaperTemplate::RuledNarrow),
            &NotebookAssets::default(),
            0,
            240,
        )
        .unwrap(),
    );
    let non_white = |im: &image::RgbaImage| {
        im.pixels()
            .filter(|p| p[0] < 250 || p[1] < 250 || p[2] < 250)
            .count()
    };
    assert!(
        non_white(&ruled) > non_white(&blank) * 2,
        "ruled paper draws its lines"
    );
}

#[test]
fn out_of_range_page_is_an_error_not_a_panic() {
    assert!(
        render_page_preview_png(
            &notebook(PaperTemplate::Blank),
            &NotebookAssets::default(),
            9,
            100
        )
        .is_err()
    );
}

#[test]
fn every_template_reaches_the_pdf_and_the_svg_with_the_same_geometry() {
    use crate::model::templates::{Prim, geometry};
    let non_white = |im: &image::RgbaImage| {
        im.pixels()
            .filter(|p| p[0] < 245 || p[1] < 245 || p[2] < 245)
            .count()
    };
    let mut blank_pixels = 0;
    for t in PaperTemplate::ALL {
        let mut nb = Notebook::new(
            "T",
            None,
            crate::model::document::CoverStyle::ALL[0],
            PaperSize::A4,
            t,
            PaperTheme::White,
        );
        nb.pages[0].strokes.clear();
        let png = render_page_preview_png(&nb, &NotebookAssets::default(), 0, 420).unwrap();
        let n = non_white(&decode(&png));
        if t == PaperTemplate::Blank {
            blank_pixels = n;
            continue;
        }
        assert!(
            n > blank_pixels + 150,
            "{t:?}: the PDF shows its template ({n} marks)"
        );
        // The SVG carries every primitive the geometry has.
        let svg = crate::engine::svg_io::page_to_svg(&nb.pages[0], true);
        let g = geometry(t, crate::model::templates::LOOK, 210.0, 297.0);
        let count = |f: fn(&Prim) -> bool| g.iter().filter(|p| f(p)).count();
        let lines = count(|p| matches!(p, Prim::Line { .. } | Prim::Rule { .. }));
        let texts = count(|p| matches!(p, Prim::Text { .. } | Prim::Label { .. }));
        assert_eq!(svg.matches("<line").count(), lines, "{t:?} lines in SVG");
        assert_eq!(svg.matches("<text").count(), texts, "{t:?} labels in SVG");
        if let Ok(dir) = std::env::var("PAPER_SHEETS") {
            std::fs::write(format!("{dir}/{t:?}.svg"), &svg).unwrap();
            std::fs::write(format!("{dir}/{t:?}.png"), &png).unwrap();
        }
    }
}
