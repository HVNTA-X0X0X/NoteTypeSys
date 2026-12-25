//! Streaming SHA-256 External Conflict Detection & Crash-Safe Atomic File Writer.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

const CHUNK_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRevision {
    pub sha256_hex: String,
    pub byte_len: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictStatus {
    Unchanged,
    MissingOnDisk,
    ModifiedExternally { disk: FileRevision },
}

pub fn hash_file_streaming(path: &Path) -> Result<FileRevision, String> {
    let f = File::open(path).map_err(|e| format!("Open `{}` for SHA-256: {e}", path.display()))?;
    let byte_len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut reader = BufReader::with_capacity(CHUNK_BYTES, f);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Read `{}` for SHA-256: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(FileRevision {
        sha256_hex: format!("{:x}", hasher.finalize()),
        byte_len,
    })
}

pub fn check_external_conflict(
    path: &Path,
    expected: &FileRevision,
) -> Result<ConflictStatus, String> {
    if !path.exists() {
        return Ok(ConflictStatus::MissingOnDisk);
    }
    let disk = hash_file_streaming(path)?;
    if disk == *expected {
        Ok(ConflictStatus::Unchanged)
    } else {
        Ok(ConflictStatus::ModifiedExternally { disk })
    }
}

pub fn write_atomic_checked(
    dest: &Path,
    data: &[u8],
    expected_revision: Option<&FileRevision>,
) -> Result<FileRevision, String> {
    if let Some(exp) = expected_revision
        && let ConflictStatus::ModifiedExternally { .. } = check_external_conflict(dest, exp)?
    {
        return Err(format!(
            "External conflict detected: `{}` was modified by another application since it was opened",
            dest.display()
        ));
    }
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Create parent dir: {e}"))?;
    }
    let tmp = dest.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
    let mut hasher = Sha256::new();
    {
        let file = File::create(&tmp).map_err(|e| format!("Create temp file: {e}"))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);
        for chunk in data.chunks(CHUNK_BYTES) {
            hasher.update(chunk);
            writer
                .write_all(chunk)
                .map_err(|e| format!("Write temp chunk: {e}"))?;
        }
        writer
            .flush()
            .map_err(|e| format!("Flush temp file: {e}"))?;
        if let Ok(inner) = writer.into_inner() {
            let _ = inner.sync_all();
        }
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Atomic rename to `{}` failed: {e}", dest.display()));
    }
    Ok(FileRevision {
        sha256_hex: format!("{:x}", hasher.finalize()),
        byte_len: data.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_external_modification_before_clobbering() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("textbook.pdf");
        let rev1 = write_atomic_checked(&target, b"v1-bytes", None).unwrap();
        assert_eq!(
            check_external_conflict(&target, &rev1).unwrap(),
            ConflictStatus::Unchanged
        );
        fs::write(&target, b"external-edit").unwrap();
        assert!(write_atomic_checked(&target, b"v2-bytes", Some(&rev1)).is_err());
    }
}
