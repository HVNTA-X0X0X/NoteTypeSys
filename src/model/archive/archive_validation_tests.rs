use super::*;
#[test]
fn a_damaged_page_is_reported_with_its_identifier() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("original.notes");
    let nb = Notebook::quick_scratchpad(None);
    save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();
    let mut original = ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut manifest = String::new();
    original
        .by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let bad = tmp.path().join("damaged.notes");
    let mut zip = ZipWriter::new(File::create(&bad).unwrap());
    zip.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(manifest.as_bytes()).unwrap();
    zip.finish().unwrap();
    let error = load_notes_archive(&bad).unwrap_err();
    assert!(error.contains(&nb.pages[0].id.to_string()));
}
