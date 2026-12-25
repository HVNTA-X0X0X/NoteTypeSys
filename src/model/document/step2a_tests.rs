use super::*;

#[test]
fn layout_rows_group_pages_per_mode() {
    assert_eq!(
        PageLayoutMode::Single.layout_rows(4),
        vec![vec![0], vec![1], vec![2], vec![3]]
    );
    assert_eq!(
        PageLayoutMode::TwoPage.layout_rows(5),
        vec![vec![0, 1], vec![2, 3], vec![4]]
    );
    assert_eq!(
        PageLayoutMode::CoverPage.layout_rows(4),
        vec![vec![0], vec![1, 2], vec![3]]
    );
    assert!(PageLayoutMode::CoverPage.layout_rows(0).is_empty());
}

#[test]
fn nested_outline_crud_operations() {
    let mut items = Vec::new();
    assert!(add_outline_child(&mut items, None, "Ch 1".into(), 0));
    assert!(add_outline_child(&mut items, None, "Ch 2".into(), 4));
    assert!(add_outline_child(
        &mut items,
        Some(&[0]),
        "Sec 1.1".into(),
        1
    ));
    assert!(rename_outline_at(&mut items, &[0, 0], "Section 1.1"));
    assert_eq!(items[0].children[0].title, "Section 1.1");

    // Indent Ch 2 under Ch 1, then move it up before Section 1.1, then outdent back
    assert!(indent_outline_at(&mut items, &[1]));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].children.len(), 2);
    assert!(move_outline_at(&mut items, &[0, 1], -1));
    assert_eq!(items[0].children[0].title, "Ch 2");
    assert!(outdent_outline_at(&mut items, &[0, 0]));
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].title, "Ch 2");

    let flat = flatten_outline_paths(&items);
    assert_eq!(flat.len(), 3);
    let removed = remove_outline_at(&mut items, &[1]).unwrap();
    assert_eq!(removed.title, "Ch 2");
    assert_eq!(items.len(), 1);
}

#[test]
fn page_searchable_text_includes_ocr_spans() {
    let mut page = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
    page.ocr_spans.push(super::super::ink::OcrSpan {
        text: "Scanned lecture theorem 7".into(),
        bounds: Aabb::from_rect(10.0, 10.0, 50.0, 8.0),
        confidence: 0.94,
    });
    assert!(page.searchable_text().contains("Scanned lecture theorem 7"));
}
