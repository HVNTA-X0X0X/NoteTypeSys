//! Automatic Content-Hashed Notebook Revision Snapshots & Point-in-Time Restoration.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::model::archive::{
    NotebookAssets, decode_notesysnote, encode_notesysnote, write_file_atomically,
};
use crate::model::document::Notebook;

pub const DEFAULT_MAX_SNAPSHOTS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotebookSnapshotMeta {
    pub id: String,
    pub notebook_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub page_count: usize,
    pub revision: u64,
    pub size_bytes: u64,
    pub sha256: String,
    pub note: String,
}

fn snapshots_dir(data_dir: &Path, notebook_id: Uuid) -> PathBuf {
    data_dir.join("snapshots").join(notebook_id.to_string())
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join("manifest.json")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn list_snapshots(data_dir: &Path, notebook_id: Uuid) -> Vec<NotebookSnapshotMeta> {
    let dir = snapshots_dir(data_dir, notebook_id);
    let Ok(raw) = fs::read_to_string(manifest_path(&dir)) else {
        return Vec::new();
    };
    let mut entries: Vec<NotebookSnapshotMeta> = serde_json::from_str(&raw).unwrap_or_default();
    entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.created_at));
    entries
}

pub fn record_snapshot_bytes(
    data_dir: &Path,
    notebook: &Notebook,
    encoded_bytes: &[u8],
    note: &str,
    max_keep: usize,
) -> Result<Option<NotebookSnapshotMeta>, String> {
    let dir = snapshots_dir(data_dir, notebook.id);
    fs::create_dir_all(&dir).map_err(|e| format!("Create snapshot dir: {e}"))?;

    let hash = sha256_hex(encoded_bytes);
    let mut entries = list_snapshots(data_dir, notebook.id);
    if entries.first().is_some_and(|latest| latest.sha256 == hash) {
        return Ok(None);
    }

    let now = Utc::now();
    let short_h = hash.get(..8).unwrap_or(&hash);
    let snap_id = format!("rev-{}-{short_h}.notesysnote", now.timestamp_millis());
    let snap_path = dir.join(&snap_id);
    write_file_atomically(&snap_path, encoded_bytes)
        .map_err(|e| format!("Write snapshot file: {e}"))?;

    let meta = NotebookSnapshotMeta {
        id: snap_id,
        notebook_id: notebook.id,
        created_at: now,
        page_count: notebook.pages.len(),
        revision: notebook.revision,
        size_bytes: encoded_bytes.len() as u64,
        sha256: hash,
        note: note.to_owned(),
    };
    entries.insert(0, meta.clone());

    let limit = max_keep.max(1);
    while entries.len() > limit {
        if let Some(old) = entries.pop() {
            let _ = fs::remove_file(dir.join(&old.id));
        }
    }

    let manifest = serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string())?;
    write_file_atomically(&manifest_path(&dir), &manifest)
        .map_err(|e| format!("Write snapshot manifest: {e}"))?;
    Ok(Some(meta))
}

pub fn capture_snapshot(
    data_dir: &Path,
    notebook: &Notebook,
    assets: &NotebookAssets,
    note: &str,
) -> Result<Option<NotebookSnapshotMeta>, String> {
    let encoded = encode_notesysnote(notebook, assets)?;
    record_snapshot_bytes(data_dir, notebook, &encoded, note, DEFAULT_MAX_SNAPSHOTS)
}

pub fn restore_snapshot(
    data_dir: &Path,
    notebook_id: Uuid,
    snap_id: &str,
) -> Result<(Notebook, NotebookAssets), String> {
    let path = snapshots_dir(data_dir, notebook_id).join(snap_id);
    let bytes = fs::read(&path).map_err(|e| format!("Read snapshot `{snap_id}`: {e}"))?;
    decode_notesysnote(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn snapshots_dedup_prune_and_restore_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let mut nb = Notebook::new(
            "Physics",
            None,
            CoverStyle::default(),
            PaperSize::A4,
            PaperTemplate::Grid,
            PaperTheme::White,
        );
        let assets = NotebookAssets::default();
        let first = capture_snapshot(tmp.path(), &nb, &assets, "initial").unwrap();
        assert!(first.is_some());
        assert!(
            capture_snapshot(tmp.path(), &nb, &assets, "dup")
                .unwrap()
                .is_none()
        );
        nb.title = "Physics v2".into();
        nb.touch();
        let second = capture_snapshot(tmp.path(), &nb, &assets, "updated").unwrap();
        assert!(second.is_some());
        let list = list_snapshots(tmp.path(), nb.id);
        assert_eq!(list.len(), 2);
        let (restored, _) = restore_snapshot(tmp.path(), nb.id, &first.unwrap().id).unwrap();
        assert_eq!(restored.title, "Physics");
    }
}
