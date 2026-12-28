//! Whole-library backup / restore as one ZIP (library index + every notebook archive).
//! The "single-file library backup" idea is from nebo-rs (MIT); this version zips NoteTypeSys'
//! own on-disk layout so nothing is converted and nothing can be lost in translation.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::archive::app_data_dir;
use super::library::{LibraryIndex, NotebookMeta};

#[derive(Debug, Clone)]
pub struct BackupSummary {
    pub files: usize,
    pub bytes: u64,
}

/// Non-destructive preview of a NoteTypeSys backup ZIP before overwriting user data (C003).
#[derive(Debug, Clone)]
pub struct BackupPreview {
    pub notebook_count: usize,
    pub total_bytes: u64,
}

/// So much may come out of a backup that says little about its size; larger backups may unpack to
/// a few times what they weigh, as almost everything in them is stored as it is.
const SMALL: u64 = 2 * 1024 * 1024 * 1024;

/// Lists and settings that belong to the user, next to the folders below.
const FILES: [&str; 13] = [
    INDEX,
    "knowledge_space.json",
    "knowledge.css",
    "school.json",
    "flights.json",
    "tasks.json",
    TASKS,
    "custom_templates.json",
    "signatures.json",
    "macros.json",
    "keybindings.json",
    "calculator.json",
    "dictation.json",
];
const INDEX: &str = "library_index.json";
/// Sealed for this user on this computer, so it never replaces another one.
const TASKS: &str = "tasks.bin";

fn is_notebook(name: &str) -> bool {
    let end = Path::new(name).extension().and_then(|e| e.to_str());
    name.starts_with("notebooks/") && end.is_some_and(|e| e == "notes" || e == "notesysnote")
}

/// What a backup holds, and what is taken out of one.
fn belongs(name: &str) -> bool {
    if super::import_safety::sanitize_archive_entry_path(name).is_err() {
        return false;
    }
    let hidden = |p: &str| p.starts_with('.') && p != super::places::BIN;
    let plain = !name.split('/').any(hidden);
    let folder = ["knowledge_files/", "brushes/"];
    FILES.contains(&name)
        || (plain && (is_notebook(name) || folder.iter().any(|f| name.starts_with(f))))
}

/// Inspect a backup ZIP safely without writing anything to disk.
pub fn preview_backup(src: &Path) -> Result<BackupPreview, String> {
    let mut ar =
        ZipArchive::new(File::open(src).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if ar.by_name("NOTESYS_BACKUP").is_err() && ar.by_name("FOLIO_BACKUP").is_err() {
        return Err("Not a NoteTypeSys library backup".into());
    }
    let mut notebook_count = 0usize;
    let mut total_bytes = 0u64;
    for i in 0..ar.len() {
        let f = ar.by_index(i).map_err(|e| e.to_string())?;
        let name = crate::model::zip_names::text(f.name(), f.name_raw());
        if !belongs(&name) {
            continue;
        }
        notebook_count += usize::from(is_notebook(&name));
        total_bytes = total_bytes.saturating_add(f.size());
    }
    Ok(BackupPreview {
        notebook_count,
        total_bytes,
    })
}

fn add_dir<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    root: &Path,
    dir: &Path,
    sum: &mut BackupSummary,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            let ours = ["notebooks", "knowledge_files", "brushes"];
            if ours
                .iter()
                .any(|d| rel == *d || rel.starts_with(&format!("{d}/")))
            {
                add_dir(zip, root, &path, sum)?;
            }
        } else if kind.is_file() && belongs(&rel) {
            let mut file = match File::open(&path) {
                Ok(f) => f,
                // Deleted a moment ago.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("{rel}: {e}")),
            };
            // Notebooks, pictures and sounds are packed already.
            let method = match rel.ends_with(".json") {
                true => CompressionMethod::Deflated,
                false => CompressionMethod::Stored,
            };
            let long = file.metadata().map_or(0, |m| m.len()) > u64::from(u32::MAX) / 2;
            let how = SimpleFileOptions::default()
                .compression_method(method)
                .large_file(long);
            zip.start_file(&rel, how).map_err(|e| e.to_string())?;
            let copied = std::io::copy(&mut file, zip).map_err(|e| format!("{rel}: {e}"))?;
            sum.files += 1;
            sum.bytes += copied;
        }
    }
    Ok(())
}

pub fn backup_library(dest: &Path) -> Result<BackupSummary, String> {
    backup_library_from(&app_data_dir(), dest)
}

fn backup_library_from(root: &Path, dest: &Path) -> Result<BackupSummary, String> {
    // Files keep their names until they are in the backup.
    let _held = super::places::hold();
    let tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or(Path::new(".")))
        .map_err(|e| e.to_string())?;
    let writer = BufWriter::with_capacity(
        64 * 1024,
        tmp.as_file().try_clone().map_err(|e| e.to_string())?,
    );
    let mut zip = ZipWriter::new(writer);
    let mut sum = BackupSummary { files: 0, bytes: 0 };
    zip.start_file("NOTESYS_BACKUP", SimpleFileOptions::default())
        .map_err(|e| e.to_string())?;
    zip.write_all(b"NoteTypeSys library backup v1")
        .map_err(|e| e.to_string())?;
    add_dir(&mut zip, root, root, &mut sum)?;
    let writer = zip.finish().map_err(|e| e.to_string())?;
    writer
        .into_inner()
        .map_err(|e| e.to_string())?
        .sync_all()
        .map_err(|e| e.to_string())?;
    tmp.persist(dest).map_err(|e| e.to_string())?;
    Ok(sum)
}

/// Staged, rollback-safe library restore: validates all entries in staging first, snapshots
/// overwritten files for automatic rollback on any error, and cleans up temp folders on drop.
pub fn restore_library(src: &Path) -> Result<BackupSummary, String> {
    restore_library_into(src, &app_data_dir())
}

pub fn restore_library_into(src: &Path, root: &Path) -> Result<BackupSummary, String> {
    let mut ar =
        ZipArchive::new(File::open(src).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if ar.by_name("NOTESYS_BACKUP").is_err() && ar.by_name("FOLIO_BACKUP").is_err() {
        return Err("Not a NoteTypeSys library backup".into());
    }
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let stage = tempfile::Builder::new()
        .prefix(".restore_stage_")
        .tempdir_in(root)
        .map_err(|e| e.to_string())?;
    let mut staged_rel_paths: Vec<String> = Vec::new();
    let mut sum = BackupSummary { files: 0, bytes: 0 };

    let limit = SMALL.saturating_add(fs::metadata(src).map_or(0, |m| m.len()).saturating_mul(3));
    let read_index = |at: &Path| {
        let bytes = fs::read(at).ok()?;
        serde_json::from_slice::<LibraryIndex>(&bytes).ok()
    };

    for i in 0..ar.len() {
        let f = ar.by_index(i).map_err(|e| e.to_string())?;
        let name = crate::model::zip_names::text(f.name(), f.name_raw());
        if !belongs(&name) || (name == TASKS && root.join(TASKS).exists()) {
            continue;
        }
        let staged_out = stage.path().join(&name);
        if let Some(p) = staged_out.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let left = limit.saturating_sub(sum.bytes);
        let mut out = File::create(&staged_out).map_err(|e| e.to_string())?;
        // Reading to the end also checks that the entry is whole.
        let n =
            std::io::copy(&mut f.take(left + 1), &mut out).map_err(|e| format!("{name}: {e}"))?;
        if n > left {
            return Err("This backup is far larger inside than it should be".into());
        }
        out.sync_all().map_err(|e| e.to_string())?;
        if name == INDEX && read_index(&staged_out).is_none() {
            return Err("The list of notebooks in this backup is damaged".into());
        }
        staged_rel_paths.push(name);
        sum.files += 1;
        sum.bytes = sum.bytes.saturating_add(n);
    }

    if staged_rel_paths.is_empty() {
        return Err("Backup contained no restorable NoteTypeSys files".into());
    }

    let (now, then) = (
        read_index(&root.join(INDEX)),
        read_index(&stage.path().join(INDEX)),
    );
    let rollback = tempfile::Builder::new()
        .prefix(".restore_rollback_")
        .tempdir_in(root)
        .map_err(|e| e.to_string())?;
    let mut committed: Vec<(String, bool)> = Vec::with_capacity(staged_rel_paths.len());

    for rel in &staged_rel_paths {
        let live = root.join(rel);
        let had_prev = live.is_file();
        if had_prev {
            let bak = rollback.path().join(rel);
            if let Some(p) = bak.parent() {
                let _ = fs::create_dir_all(p);
            }
            if let Err(e) = fs::rename(&live, &bak) {
                rollback_committed(root, rollback.path(), &committed);
                return Err(format!("Could not snapshot existing file {rel}: {e}"));
            }
        }
        if let Some(p) = live.parent()
            && let Err(e) = fs::create_dir_all(p)
        {
            rollback_committed(root, rollback.path(), &committed);
            return Err(e.to_string());
        }
        let commit_res = fs::rename(stage.path().join(rel), &live);
        if let Err(e) = commit_res {
            committed.push((rel.clone(), had_prev));
            rollback_committed(root, rollback.path(), &committed);
            return Err(format!(
                "Restore failed while committing {rel} (rolled back): {e}"
            ));
        }
        committed.push((rel.clone(), had_prev));
    }
    if let (Some(now), Some(then)) = (now, then) {
        drop_moved(&root.join("notebooks"), &now, &then, &staged_rel_paths);
    }
    Ok(sum)
}

/// A notebook that was renamed since the backup is there twice now. The restored one stays.
fn drop_moved(root: &Path, now: &LibraryIndex, then: &LibraryIndex, restored: &[String]) {
    let place = |n: &NotebookMeta| match &n.file {
        Some(f) => f.clone(),
        None => format!("{}.{}", n.id, super::archive::NATIVE_EXT),
    };
    let came = |file: &str| {
        let name = format!("notebooks/{file}").to_lowercase();
        restored.iter().any(|r| r.to_lowercase() == name)
    };
    for old in &then.notebooks {
        let was = place(old);
        let Some(is) = now.notebooks.iter().find(|n| n.id == old.id).map(place) else {
            continue;
        };
        let file = root.join(&is);
        if came(&was) && !came(&is) && belongs(&format!("notebooks/{is}")) {
            let _ = fs::remove_file(&file);
            super::places::clear_empty(root, &file);
        }
    }
}

fn rollback_committed(root: &Path, rollback_dir: &Path, committed: &[(String, bool)]) {
    for (rel, had_prev) in committed.iter().rev() {
        let live = root.join(rel);
        if *had_prev {
            let bak = rollback_dir.join(rel);
            let _ = fs::rename(&bak, &live);
        } else {
            let _ = fs::remove_file(&live);
        }
    }
}

#[cfg(test)]
mod fault_injection_tests {
    use super::*;

    #[test]
    fn rejects_non_backup_zip_and_path_traversal_entries() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.zip");
        {
            let mut z = ZipWriter::new(File::create(&bad).unwrap());
            z.start_file("random.txt", SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"not a backup").unwrap();
            z.finish().unwrap();
        }
        assert!(preview_backup(&bad).is_err());

        let traversal = dir.path().join("trav.zip");
        {
            let mut z = ZipWriter::new(File::create(&traversal).unwrap());
            z.start_file("NOTESYS_BACKUP", SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"v1").unwrap();
            z.start_file("notebooks/../../evil.notes", SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"evil").unwrap();
            z.start_file("library_index.json", SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"{}").unwrap();
            z.finish().unwrap();
        }
        let prev = preview_backup(&traversal).unwrap();
        assert_eq!(prev.notebook_count, 0, "traversal entry must be rejected");
    }

    #[test]
    fn a_backup_brings_everything_back() {
        use super::super::archive::{
            NotebookAssets, build_notebook_meta, load_notes_archive, save_notes_archive,
        };
        use super::super::document::Notebook;
        let dir = tempfile::tempdir().unwrap();
        let (root, zip) = (dir.path().join("library"), dir.path().join("b.zip"));
        let books = root.join("notebooks");
        let mut index = LibraryIndex::default();
        let mut save = |place: &str, title: &str| {
            let mut nb = Notebook::new_text_document(title, None);
            nb.flow_text = format!("Text of {title}");
            let file = books.join(place);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            save_notes_archive(&file, &nb, &NotebookAssets::default()).unwrap();
            let mut meta = build_notebook_meta(&nb, 1);
            meta.file = Some(place.into());
            index.notebooks.push(meta);
        };
        save("Loose.notesysnote", "Loose");
        save("School/Biology/Cells.notesysnote", "Cells");
        save(".trash/Old.notesysnote", "Old");
        let list = serde_json::to_vec(&index).unwrap();
        for (name, bytes) in [
            (INDEX, &list[..]),
            ("knowledge_space.json", b"{\"notes\":[]}"),
            ("knowledge_files/a.png", b"picture"),
            ("notebooks/.recovery/x/1.notesysnote", b"not this"),
            ("cloud/accounts.json", b"not this"),
        ] {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        assert_eq!(backup_library_from(&root, &zip).unwrap().files, 6);
        assert_eq!(preview_backup(&zip).unwrap().notebook_count, 3);

        // Into an empty folder.
        let empty = dir.path().join("empty");
        assert_eq!(restore_library_into(&zip, &empty).unwrap().files, 6);
        let cells = "notebooks/School/Biology/Cells.notesysnote";
        let (nb, _) = load_notes_archive(&empty.join(cells)).unwrap();
        assert_eq!(nb.flow_text, "Text of Cells");
        assert!(empty.join("notebooks/.trash/Old.notesysnote").is_file());
        assert!(empty.join("knowledge_files/a.png").is_file());

        // Over a library in which one was renamed and one was changed.
        fs::rename(root.join(cells), books.join("Cells 2.notesysnote")).unwrap();
        index.notebooks[1].file = Some("Cells 2.notesysnote".into());
        fs::write(root.join(INDEX), serde_json::to_vec(&index).unwrap()).unwrap();
        fs::write(books.join("Loose.notesysnote"), b"broken").unwrap();
        restore_library_into(&zip, &root).unwrap();
        assert!(root.join(cells).is_file() && !books.join("Cells 2.notesysnote").exists());
        assert!(load_notes_archive(&books.join("Loose.notesysnote")).is_ok());
        assert_eq!(fs::read(root.join(INDEX)).unwrap(), list);
    }

    #[test]
    fn truncated_corrupt_zip_fails_cleanly_without_panic() {
        let dir = tempfile::tempdir().unwrap();
        let truncated = dir.path().join("cut.zip");
        fs::write(&truncated, b"PK\x03\x04truncated_mid_write").unwrap();
        assert!(preview_backup(&truncated).is_err());
        assert!(restore_library(&truncated).is_err());
    }
}
