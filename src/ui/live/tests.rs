use super::*;
use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::TextBox;

fn app() -> (egui::Context, NoteSysApp) {
    let _ = crate::bench::test_data_dir();
    let ctx = egui::Context::default();
    let mut app = NoteSysApp::with_context(&ctx, None);
    app.library.notebooks.clear();
    app.open_docs.clear();
    (ctx, app)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn boxes(app: &NoteSysApp) -> Vec<String> {
    let page = &app.open_docs[0].notebook.pages[0];
    page.text_boxes.iter().map(|t| t.text.clone()).collect()
}

fn write(app: &mut NoteSysApp, text: &str) {
    let page = &mut app.open_docs[0].notebook.pages[0];
    page.text_boxes.push(TextBox {
        id: Uuid::new_v4(),
        text: text.into(),
        ..Default::default()
    });
}

#[test]
fn two_windows_edit_one_notebook() {
    let ((ca, mut a), (cb, mut b)) = (app(), app());
    let nb = Notebook::new(
        "Shared",
        None,
        CoverStyle::NoCover,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    let mut assets = archive::NotebookAssets::default();
    assets.files.insert("img_1.png".into(), vec![1, 2, 3]);
    a.create_and_open_notebook(nb, assets);
    write(&mut a, "before");
    start(&mut a, &ca).unwrap();
    let run = a.live.running.as_ref().unwrap();
    b.live.code = run.code.to_lowercase();
    b.live.address = format!("127.0.0.1:{}", run.net.addr.port());
    b.live.name = "Bo".into();
    join(&mut b, &cb);
    until("the notebook", || {
        tick(&mut a, &ca);
        tick(&mut b, &cb);
        assert_eq!(b.live.error, "");
        !b.open_docs.is_empty()
    });
    assert_ne!(a.open_docs[0].notebook.id, b.open_docs[0].notebook.id);
    assert_eq!(boxes(&b), ["before"]);
    assert!(b.open_docs[0].assets.files.contains_key("img_1.png"));
    // Both write at the same time, and one adds a picture.
    write(&mut a, "from a");
    write(&mut b, "from b");
    let files = &mut b.open_docs[0].assets.files;
    files.insert("img_2.png".into(), vec![4; 300_000]);
    until("the changes", || {
        tick(&mut a, &ca);
        tick(&mut b, &cb);
        boxes(&a).len() == 3 && boxes(&b).len() == 3
    });
    assert_eq!(boxes(&a), boxes(&b));
    let picture = a.open_docs[0].assets.files.get("img_2.png");
    assert_eq!(picture.map(Vec::len), Some(300_000));
    let id = a.open_docs[0].notebook.id;
    assert_eq!(a.live.in_notebook(id), Some(vec!["Bo".to_owned()]));
    // The host stops: the copy stays, and is on its own.
    a.live.running = None;
    until("the end", || {
        tick(&mut b, &cb);
        b.live.running.is_none()
    });
    assert_eq!(boxes(&b).len(), 3);
}

#[test]
fn a_file_name_cannot_leave_its_place() {
    let file = |name: &str| unpack_file(&[&[name.len() as u8], name.as_bytes(), b"x"].concat());
    assert_eq!(file("img_1.png"), Some(("img_1.png".into(), b"x".to_vec())));
    for bad in ["", "../a", "a/b", "a\\b", "C:a", ".hidden", "a\0b"] {
        assert_eq!(file(bad), None, "{bad:?}");
    }
    assert_eq!(unpack_file(&[200, b'a']), None);
    assert!(unpack(&[1, 2, 3]).is_none());
}
