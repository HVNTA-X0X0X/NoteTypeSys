use super::*;
use crate::model::lock::{self, ERR_BAD_PASSWORD, ERR_LOCKED, KdfParams};

fn fixture() -> (tempfile::TempDir, std::path::PathBuf, Notebook) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nb.notes");
    let mut nb = Notebook::quick_scratchpad(None);
    nb.title = "Top secret thesis".into();
    save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();
    (dir, path, nb)
}

#[test]
fn locked_file_contains_no_readable_content() {
    let (_d, path, nb) = fixture();
    lock_notes_archive_with(&path, "pw", KdfParams::TEST).unwrap();
    let raw = fs::read(&path).unwrap();
    assert!(lock::is_locked_bytes(&raw));
    let hay = String::from_utf8_lossy(&raw);
    assert!(!hay.contains("Top secret thesis"), "title leaked");
    assert!(!hay.contains("manifest.json"), "zip directory leaked");
    assert!(!hay.contains(&nb.pages[0].id.to_string()), "page id leaked");
    lock::forget_key(&path);
}

#[test]
fn locked_notebook_cannot_be_opened_without_the_password() {
    let (_d, path, _) = fixture();
    lock_notes_archive_with(&path, "pw", KdfParams::TEST).unwrap();
    lock::forget_key(&path); // as after an app restart
    assert_eq!(load_notes_archive(&path).err().unwrap(), ERR_LOCKED);
    assert_eq!(
        unlock_notes_archive(&path, "nope").err().unwrap(),
        ERR_BAD_PASSWORD
    );
    assert!(
        lock::key_for(&path).is_none(),
        "a failed attempt must not leave a key behind"
    );
}

#[test]
fn unlock_then_save_keeps_the_file_encrypted() {
    let (_d, path, nb) = fixture();
    lock_notes_archive_with(&path, "pw", KdfParams::TEST).unwrap();
    lock::forget_key(&path);
    let (mut opened, assets) = unlock_notes_archive(&path, "pw").unwrap();
    assert_eq!(opened.title, "Top secret thesis");
    assert_eq!(opened.pages.len(), nb.pages.len());
    opened.title = "Edited while unlocked".into();
    save_notes_archive(&path, &opened, &assets).unwrap();
    assert!(
        lock::is_locked_file(&path),
        "saving must not strip the lock"
    );
    assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("Edited while unlocked"));
    // reopen in-session without re-typing the password, then after a 'restart'
    assert_eq!(
        load_notes_archive(&path).unwrap().0.title,
        "Edited while unlocked"
    );
    lock::forget_key(&path);
    assert_eq!(
        unlock_notes_archive(&path, "pw").unwrap().0.title,
        "Edited while unlocked"
    );
    lock::forget_key(&path);
}

#[test]
fn removing_the_lock_needs_the_password() {
    let (_d, path, _) = fixture();
    lock_notes_archive_with(&path, "pw", KdfParams::TEST).unwrap();
    assert_eq!(
        remove_notes_lock(&path, "wrong").err().unwrap(),
        ERR_BAD_PASSWORD
    );
    assert!(lock::is_locked_file(&path));
    remove_notes_lock(&path, "pw").unwrap();
    assert!(!lock::is_locked_file(&path));
    assert!(lock::key_for(&path).is_none());
    assert_eq!(
        load_notes_archive(&path).unwrap().0.title,
        "Top secret thesis"
    );
}

#[test]
fn changing_the_password_invalidates_the_old_one() {
    let (_d, path, _) = fixture();
    lock_notes_archive_with(&path, "old", KdfParams::TEST).unwrap();
    assert_eq!(
        change_notes_password_with(&path, "bad", "new", KdfParams::TEST)
            .err()
            .unwrap(),
        ERR_BAD_PASSWORD
    );
    change_notes_password_with(&path, "old", "new", KdfParams::TEST).unwrap();
    lock::forget_key(&path);
    assert_eq!(
        unlock_notes_archive(&path, "old").err().unwrap(),
        ERR_BAD_PASSWORD
    );
    assert!(unlock_notes_archive(&path, "new").is_ok());
    lock::forget_key(&path);
}

#[test]
fn locking_twice_is_refused_and_does_not_corrupt() {
    let (_d, path, _) = fixture();
    lock_notes_archive_with(&path, "pw", KdfParams::TEST).unwrap();
    assert!(lock_notes_archive_with(&path, "other", KdfParams::TEST).is_err());
    lock::forget_key(&path);
    assert!(unlock_notes_archive(&path, "pw").is_ok());
    lock::forget_key(&path);
}

#[test]
fn locked_notebooks_hide_their_text_from_the_library_index() {
    let id = uuid::Uuid::new_v4();
    let mut nb = Notebook::quick_scratchpad(None);
    nb.id = id;
    nb.flow_text = "confidential budget numbers".into();
    let path = notebook_archive_path(id);
    // Simulate a protected notebook by registering a key for its library path.
    lock::remember_key(&path, lock::new_key("pw", KdfParams::TEST).unwrap());
    let meta = build_notebook_meta(&nb, 0);
    lock::forget_key(&path);
    assert!(meta.locked);
    assert!(
        meta.search_corpus.is_empty(),
        "index would leak locked text"
    );
    let open_meta = build_notebook_meta(&nb, 0);
    assert!(!open_meta.locked);
    assert!(open_meta.search_corpus.contains("confidential"));
}
