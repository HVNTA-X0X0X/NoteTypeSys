//! Non-blocking library mutations, archive metadata patching, and Recycling Bin operations.

use crate::model::archive::notebook_archive_path;
use crate::model::document::CoverStyle;
use crate::model::document::DocumentKind;
#[cfg(debug_assertions)]
use crate::model::library::Folder;
use crate::model::library::NotebookMeta;
use crate::ui::state::NoteSysApp;
use uuid::Uuid;

/// Apply a fast manifest-only metadata mutation to an unopened `.notesysnote` archive on the
/// unified [`crate::engine::job_pool::JobPool`] — never blocks the UI thread and never
/// decompresses/re-compresses pages or PDFs.
pub(crate) fn patch_notebook_archive_async(
    id: Uuid,
    patch: impl FnOnce(&mut crate::model::archive::ArchiveManifest) + Send + 'static,
) {
    let held = crate::model::places::hold();
    let path = notebook_archive_path(id);
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let _held = held;
        let lock = crate::model::replaced::lock(id);
        let _alone = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = crate::model::archive::patch_notes_archive_manifest(&path, patch) {
            log_warn!("library", "Background manifest patch failed for {id}: {e}");
        }
    });
}

/// Copy a notebook off the UI thread via fast file copy + manifest-only ID/title patch
/// (refused for a locked notebook so encrypted content is never written unencrypted).
pub(in crate::ui) fn duplicate_notebook(app: &mut NoteSysApp, nb: &NotebookMeta) {
    if nb.locked {
        app.notify("Remove the password before duplicating a locked notebook.");
        return;
    }
    let src = notebook_archive_path(nb.id);
    if !src.exists() {
        app.notify("Could not find source file to duplicate.");
        return;
    }
    let new_id = Uuid::new_v4();
    let new_title = crate::i18n::fill("Copy of {}", &[&nb.title]);
    let mut meta = nb.clone();
    meta.id = new_id;
    meta.file = None;
    meta.title = new_title.clone();
    meta.created_at = chrono::Utc::now();
    meta.modified_at = meta.created_at;
    meta.favorite = false;
    meta.trashed = false;
    app.library.notebooks.push(meta);
    app.persist_library();

    crate::model::places::name_new(&crate::model::places::root(), &mut app.library, new_id);
    let (src, dst) = (notebook_archive_path(nb.id), notebook_archive_path(new_id));
    let held = crate::model::places::hold();
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let _held = held;
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::copy(&src, &dst) {
            log_warn!(
                "library",
                "Failed to duplicate archive to {}: {e}",
                dst.display()
            );
            return;
        }
        if let Err(e) = crate::model::archive::patch_notes_archive_manifest(&dst, move |m| {
            m.id = new_id;
            m.title = new_title;
            m.favorite = false;
            m.trashed = false;
        }) {
            log_warn!(
                "library",
                "Manifest patch on duplicated archive failed: {e}"
            );
        }
    });
    app.notify(crate::i18n::fill("Duplicated \"{}\"", &[&nb.title]));
}

/// Switch a notebook between Notebook and Whiteboard, in the library, on disk and in open tabs.
pub(super) fn convert_notebook(app: &mut NoteSysApp, id: Uuid, target_kind: DocumentKind) {
    if let Some(x) = app.library.notebooks.iter_mut().find(|x| x.id == id) {
        x.kind = target_kind;
    }
    let mut is_open = false;
    for d in &mut app.open_docs {
        if d.notebook.id == id {
            d.notebook.kind = target_kind;
            d.dirty = true;
            is_open = true;
        }
    }
    if !is_open {
        patch_notebook_archive_async(id, move |nb| {
            nb.kind = target_kind;
        });
    }
    app.persist_library();
}

/// Switch a notebook's cover in the library, on disk and in any open tab.
pub(super) fn set_notebook_cover(app: &mut NoteSysApp, id: Uuid, cover: CoverStyle) {
    if let Some(m) = app.library.notebooks.iter_mut().find(|x| x.id == id) {
        m.cover = cover;
        if m.locked {
            // The file is encrypted: only the card changes until it is next saved while unlocked.
        }
    }
    let mut is_open = false;
    for d in &mut app.open_docs {
        if d.notebook.id == id {
            d.notebook.cover = cover;
            d.dirty = true;
            is_open = true;
        }
    }
    if !is_open {
        patch_notebook_archive_async(id, move |nb| {
            nb.cover = cover;
        });
    }
    app.persist_library();
}

/// Take a notebook out of the Recycling Bin.
pub(super) fn restore_notebook(app: &mut NoteSysApp, id: Uuid) {
    if let Some(x) = app.library.notebooks.iter_mut().find(|x| x.id == id) {
        x.trashed = false;
    }
    app.persist_library();
}

/// Delete a notebook's file and library entry for good.
pub(super) fn remove_all_local_notebook_files(id: Uuid) {
    let dir = crate::model::archive::app_data_dir().join("notebooks");
    for ext in [crate::model::archive::NATIVE_EXT, "notes", "pdf", "tmp"] {
        let p = dir.join(format!("{id}.{ext}"));
        let _ = crate::model::recovery::clear(&p);
        let _ = std::fs::remove_file(&p);
    }
    let archive = notebook_archive_path(id);
    let _ = crate::model::recovery::clear(&archive);
    let _ = std::fs::remove_file(&archive);
    crate::model::places::forget(&dir, id);
    crate::model::places::clear_empty(&dir, &archive);
}

pub(super) fn delete_notebook_forever(app: &mut NoteSysApp, id: Uuid) {
    let title = app
        .library
        .notebooks
        .iter()
        .find(|n| n.id == id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| id.to_string());
    // Delete local files entirely; keep remote cloud copy untouched when synced to cloud.
    app.cloud.local.forget_notebook(id);
    app.cloud.save_local();
    remove_all_local_notebook_files(id);
    app.library.notebooks.retain(|x| x.id != id);
    app.open_docs.retain(|d| d.notebook.id != id);
    app.active_tab = app.active_tab.min(app.open_docs.len().saturating_sub(1));
    app.persist_library();
    log_info!(
        "library",
        "Deleted document permanently from local storage: \"{title}\" ({id})"
    );
}

/// Worst realistic library: long and unbreakable names, one-letter, emoji-only, CJK, RTL, file-name
/// shapes, plus enough items to show the unvirtualised-grid cost. Never saved.
#[cfg(debug_assertions)]
pub(super) fn stress_fixture_cached() -> &'static (Vec<Folder>, Vec<NotebookMeta>) {
    static CACHE: std::sync::OnceLock<(Vec<Folder>, Vec<NotebookMeta>)> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(stress_fixture)
}

#[cfg(debug_assertions)]
pub(super) fn stress_fixture() -> (Vec<Folder>, Vec<NotebookMeta>) {
    use crate::model::document::{CoverStyle, DocumentKind, PaperSize, PaperTemplate, PaperTheme};
    let names = [
        "Aleksandra Wi\u{15b}niewska-Kowalczyk \u{2014} Quarterly Strategy Review & Roadmap Planning Offsite Notes (FINAL v12)",
        "Jo",
        "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30ce}\u{30fc}\u{30c8} \u{2014} \u{6570}\u{5b66}\u{3068}\u{7269}\u{7406} \u{1f9ea}\u{2728}",
        "\u{1f3a8}",
        "Q3-report-final-FINAL-v12-reallyfinal-2026-11-20.pdf",
        "A",
        "\u{645}\u{644}\u{627}\u{62d}\u{638}\u{627}\u{62a} \u{627}\u{644}\u{627}\u{62c}\u{62a}\u{645}\u{627}\u{639} \u{627}\u{644}\u{623}\u{633}\u{628}\u{648}\u{639}\u{64a}",
        "Supercalifragilisticexpialidocious_Supercalifragilisticexpialidocious_notes",
        "1 note",
    ];
    let now = chrono::Utc::now();
    let folders: Vec<Folder> = names
        .iter()
        .take(4)
        .map(|n| Folder::new(*n, None))
        .collect();
    let mut notebooks = Vec::new();
    for i in 0..220usize {
        let title = if i < names.len() {
            names[i].to_string()
        } else {
            crate::i18n::fill("Lecture {} — week {}", &[&i, &(i % 13)])
        };
        notebooks.push(NotebookMeta {
            id: uuid::Uuid::new_v4(),
            title,
            kind: [
                DocumentKind::Notebook,
                DocumentKind::TextDocument,
                DocumentKind::Whiteboard,
            ][i % 3],
            workspace: crate::i18n::say("Personal").into(),
            folder_id: None,
            cover: CoverStyle::ALL[i % CoverStyle::ALL.len()],
            default_size: PaperSize::A4,
            default_template: PaperTemplate::RuledNarrow,
            default_theme: PaperTheme::White,
            page_count: if i == 5 { 1 } else { 1 + i % 480 },
            bookmarked_pages: Vec::new(),
            favorite: i.is_multiple_of(7),
            trashed: false,
            is_pdf_document: i.is_multiple_of(5),
            created_at: now,
            modified_at: now,
            file_size_bytes: 0,
            tags: Vec::new(),
            search_corpus: String::new(),
            pos: None,
            locked: i % 17 == 3,
            file: None,
        });
    }
    (folders, notebooks)
}

pub(crate) fn empty_trash(app: &mut NoteSysApp) {
    let to_delete: Vec<(Uuid, String)> = app
        .library
        .notebooks
        .iter()
        .filter(|n| n.trashed)
        .map(|n| (n.id, n.title.clone()))
        .collect();
    let count = to_delete.len();
    let deleted_ids: std::collections::HashSet<Uuid> =
        to_delete.iter().map(|(id, _)| *id).collect();
    for (id, title) in to_delete {
        app.cloud.local.forget_notebook(id);
        remove_all_local_notebook_files(id);
        log_info!(
            "library",
            "Permanently deleted trashed document from local storage: \"{title}\" ({id})"
        );
    }
    app.cloud.save_local();
    app.library.notebooks.retain(|n| !n.trashed);
    app.library.folders.retain(|f| !f.trashed);
    app.open_docs
        .retain(|d| !deleted_ids.contains(&d.notebook.id));
    app.active_tab = app.active_tab.min(app.open_docs.len().saturating_sub(1));
    app.persist_library();
    log_info!(
        "library",
        "Emptied Recycling Bin permanently ({count} document(s))"
    );
    app.notify(crate::i18n::fill(
        "Emptied Recycling Bin ({count} document(s) permanently deleted)",
        &[&count],
    ));
}
