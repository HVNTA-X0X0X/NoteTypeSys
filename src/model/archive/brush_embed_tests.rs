use super::*;
use crate::engine::graphite::{Curve, StampBrush};
use crate::model::ink::{PenTool, RgbaColor, Stroke, StrokeSample};

#[test]
fn notebook_carries_its_brushes_to_another_computer() {
    let lib = tempfile::tempdir().unwrap();
    let brush = StampBrush {
        name: "Portable brush".into(),
        spacing: 0.37,
        size_curve: Curve::identity(),
        ..Default::default()
    };
    let id = crate::model::brushes::add_to_library_in(lib.path(), brush).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nb.notes");
    let mut nb = Notebook::quick_scratchpad(None);
    let samples = vec![
        StrokeSample {
            x: 5.0,
            y: 5.0,
            pressure: 0.5,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: 0,
            twist: 0.0,
        },
        StrokeSample {
            x: 9.0,
            y: 6.0,
            pressure: 0.5,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: 10,
            twist: 0.0,
        },
    ];
    let mut stroke = Stroke::new(PenTool::Pencil, RgbaColor::rgb(0, 0, 0), 0.7, samples);
    stroke.brush = Some(id);
    nb.pages[0].strokes.push(stroke);
    save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();

    // "Another computer": the brush is not in the library or the registry.
    crate::model::brushes::forget_everywhere(id);
    assert!(!crate::model::brushes::contains(id));
    let (loaded, _) = load_notes_archive(&path).unwrap();
    assert!(
        crate::model::brushes::contains(id),
        "embedded brush must be restored on load"
    );
    assert_eq!(loaded.pages[0].strokes[0].brush, Some(id));
    assert!((crate::model::brushes::get(id).unwrap().spacing - 0.37).abs() < 1e-6);
    assert!(
        !crate::model::brushes::list().iter().any(|(i, _)| *i == id),
        "embedded brushes stay out of the library"
    );
}

#[test]
fn notebooks_without_imported_brushes_embed_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.notes");
    save_notes_archive(
        &path,
        &Notebook::quick_scratchpad(None),
        &NotebookAssets::default(),
    )
    .unwrap();
    let mut zip = ZipArchive::new(File::open(&path).unwrap()).unwrap();
    assert!((0..zip.len()).all(|i| {
        !zip.by_index(i)
            .unwrap()
            .name()
            .unwrap()
            .starts_with("brushes/")
    }));
}
