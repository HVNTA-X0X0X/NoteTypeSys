//! Opening a `.notes` file: whole, in batches, or its first page only.

use super::*;

/// Single-pass authoritative notebook-open entry point (P0.1 / P0.3).
/// Acquires, validates, decodes, and builds the complete logical `Notebook` + `NotebookAssets`
/// before returning; never publishes a partial document and never re-opens the same archive.
pub fn open_notebook_authoritative(
    path: &Path,
    expected_id: Option<Uuid>,
    cancel: &std::sync::atomic::AtomicBool,
    mut on_stage: impl FnMut(OpenStage),
) -> Result<(Notebook, NotebookAssets), ArchiveOpenError> {
    use std::sync::atomic::Ordering;

    let file_size_bytes = fs::metadata(path).ok().map(|m| m.len());
    if cancel.load(Ordering::Relaxed) {
        on_stage(OpenStage::Cancelled);
        return Err(ArchiveOpenError {
            stage: OpenStage::Cancelled,
            code: ArchiveOpenErrorCode::Cancelled,
            message: super::super::nsn::ERR_CANCELLED.into(),
            file_size_bytes,
        });
    }

    on_stage(OpenStage::Reading);
    ARCHIVE_AUTHORITATIVE_OPEN_COUNT.with(|c| c.set(c.get() + 1));

    let mut open_src =
        |src: &mut dyn EntrySource| -> Result<(Notebook, NotebookAssets), ArchiveOpenError> {
            if cancel.load(Ordering::Relaxed) {
                on_stage(OpenStage::Cancelled);
                return Err(ArchiveOpenError {
                    stage: OpenStage::Cancelled,
                    code: ArchiveOpenErrorCode::Cancelled,
                    message: super::super::nsn::ERR_CANCELLED.into(),
                    file_size_bytes,
                });
            }
            on_stage(OpenStage::Validating);
            let all_names = src.names();
            validate_archive_entries(&all_names).map_err(|e| {
                ArchiveOpenError::from_msg(OpenStage::Validating, e, file_size_bytes)
            })?;
            let manifest_raw = src.read("manifest.json").map_err(|e| {
                ArchiveOpenError::from_msg(OpenStage::Validating, e, file_size_bytes)
            })?;
            let manifest: ArchiveManifest = serde_json::from_slice(&manifest_raw).map_err(|e| {
                ArchiveOpenError::from_msg(OpenStage::Validating, e.to_string(), file_size_bytes)
            })?;
            if !matches!(manifest.format_version, 1 | 2) {
                return Err(ArchiveOpenError {
                    stage: OpenStage::Validating,
                    code: ArchiveOpenErrorCode::UnsupportedVersion,
                    message:
                        "Unsupported NoteTypeSys archive version. Update NoteTypeSys to open this notebook."
                            .into(),
                    file_size_bytes,
                });
            }
            if manifest.page_ids.is_empty() {
                return Err(ArchiveOpenError {
                    stage: OpenStage::Validating,
                    code: ArchiveOpenErrorCode::MalformedArchive,
                    message: "Missing archive page list".into(),
                    file_size_bytes,
                });
            }
            if manifest.page_ids.len() > MAX_NOTEBOOK_PAGES {
                return Err(ArchiveOpenError {
                    stage: OpenStage::Validating,
                    code: ArchiveOpenErrorCode::LimitExceeded,
                    message: format!("Notebook exceeds {MAX_NOTEBOOK_PAGES} page safety limit."),
                    file_size_bytes,
                });
            }
            if let Some(exp) = expected_id
                && manifest.id != exp
            {
                return Err(ArchiveOpenError {
                    stage: OpenStage::Validating,
                    code: ArchiveOpenErrorCode::IdMismatch,
                    message: format!(
                        "Archive ID mismatch (expected {exp}, found {}).",
                        manifest.id
                    ),
                    file_size_bytes,
                });
            }

            on_stage(OpenStage::Initializing);
            let (nb, assets) = load_notes_from_source(src, cancel, None).map_err(|e| {
                let st = if e == super::super::nsn::ERR_CANCELLED {
                    OpenStage::Cancelled
                } else {
                    OpenStage::Initializing
                };
                ArchiveOpenError::from_msg(st, e, file_size_bytes)
            })?;
            if let Some(exp) = expected_id
                && nb.id != exp
            {
                return Err(ArchiveOpenError {
                    stage: OpenStage::Initializing,
                    code: ArchiveOpenErrorCode::IdMismatch,
                    message: format!("Archive ID mismatch (expected {exp}, found {}).", nb.id),
                    file_size_bytes,
                });
            }
            on_stage(OpenStage::Ready);
            Ok((nb, assets))
        };

    let res = if super::super::lock::is_locked_file(path) {
        let Some(key) = super::super::lock::key_for(path) else {
            on_stage(OpenStage::Failed);
            return Err(ArchiveOpenError {
                stage: OpenStage::Failed,
                code: ArchiveOpenErrorCode::Locked,
                message: super::super::lock::ERR_LOCKED.into(),
                file_size_bytes,
            });
        };
        let bytes = fs::read(path).map_err(|e| ArchiveOpenError {
            stage: OpenStage::Reading,
            code: ArchiveOpenErrorCode::Io,
            message: e.to_string(),
            file_size_bytes,
        })?;
        if cancel.load(Ordering::Relaxed) {
            on_stage(OpenStage::Cancelled);
            return Err(ArchiveOpenError {
                stage: OpenStage::Cancelled,
                code: ArchiveOpenErrorCode::Cancelled,
                message: super::super::nsn::ERR_CANCELLED.into(),
                file_size_bytes,
            });
        }
        let plain = super::super::lock::open_with_key(&bytes, &key)
            .map_err(|e| ArchiveOpenError::from_msg(OpenStage::Reading, e, file_size_bytes))?;
        if super::super::nsn::has_magic(&plain) {
            let mut a = super::super::nsn::NsnArchive::parse(plain)
                .map_err(|e| ArchiveOpenError::from_msg(OpenStage::Reading, e, file_size_bytes))?;
            open_src(&mut a)
        } else {
            let mut z = ZipSource(ZipArchive::new(Cursor::new(plain)).map_err(|e| {
                ArchiveOpenError::from_msg(OpenStage::Reading, e.to_string(), file_size_bytes)
            })?);
            open_src(&mut z)
        }
    } else {
        let mut file = File::open(path).map_err(|e| ArchiveOpenError {
            stage: OpenStage::Reading,
            code: ArchiveOpenErrorCode::Io,
            message: e.to_string(),
            file_size_bytes,
        })?;
        let mut magic = [0u8; 8];
        let n = file.read(&mut magic).map_err(|e| ArchiveOpenError {
            stage: OpenStage::Reading,
            code: ArchiveOpenErrorCode::Io,
            message: e.to_string(),
            file_size_bytes,
        })?;
        if super::super::nsn::has_magic(&magic[..n]) {
            let mut nsn = super::super::nsn::NsnFile::open_cancellable(path, cancel)
                .map_err(|e| ArchiveOpenError::from_msg(OpenStage::Reading, e, file_size_bytes))?;
            open_src(&mut nsn)
        } else {
            drop(file);
            let file = File::open(path).map_err(|e| ArchiveOpenError {
                stage: OpenStage::Reading,
                code: ArchiveOpenErrorCode::Io,
                message: e.to_string(),
                file_size_bytes,
            })?;
            let mut z = ZipSource(ZipArchive::new(file).map_err(|e| {
                ArchiveOpenError::from_msg(OpenStage::Reading, e.to_string(), file_size_bytes)
            })?);
            open_src(&mut z)
        }
    };

    if let Err(ref err) = res {
        if err.code == ArchiveOpenErrorCode::Cancelled {
            on_stage(OpenStage::Cancelled);
        } else {
            on_stage(OpenStage::Failed);
        }
    }
    res
}

/// One progressive background hydration batch emitted after the initial editable page.
pub struct HydrationBatch {
    pub pages: Vec<Page>,
    pub assets: NotebookAssets,
}

/// Single-open progressive loader: opens & verifies the archive ONCE, emits the editable first
/// page immediately via `on_first_page`, and if more pages exist, hydrates them in prioritized
/// batches (nearest neighbors first) without re-decoding the initial page.
pub fn load_notebook_progressive_batched_cancellable(
    path: &Path,
    target_page_hint: Option<usize>,
    cancel: &std::sync::atomic::AtomicBool,
    mut on_first_page: impl FnMut(Notebook, NotebookAssets, Vec<Uuid>) -> bool,
    mut on_batch: impl FnMut(HydrationBatch) -> bool,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if cancel.load(Ordering::Relaxed) {
        return Err(super::super::nsn::ERR_CANCELLED.into());
    }
    let mut run_on_src = |src: &mut dyn EntrySource| -> Result<(), String> {
        let (nb, assets, unhydrated, format_version, page_ids, target_idx) =
            load_first_page_with_meta(src, target_page_hint, cancel)?;
        let has_more = !unhydrated.is_empty();
        let mut total_unpacked: usize = assets.files.iter().map(|(_, v)| v.len()).sum();
        let mut loaded_keys: std::collections::HashSet<String> = if has_more {
            assets.files.keys().cloned().collect()
        } else {
            std::collections::HashSet::new()
        };
        if !on_first_page(nb, assets, unhydrated) || !has_more || cancel.load(Ordering::Relaxed) {
            return Ok(());
        }

        const BATCH_MAX_PAGES: usize = 16;
        const BATCH_MAX_BYTES: usize = 8 * 1024 * 1024;

        // Order remaining page indices by distance from `target_idx` so adjacent pages hydrate first.
        let mut order: Vec<usize> = (0..page_ids.len()).filter(|&i| i != target_idx).collect();
        order.sort_by_key(|&i| (i.abs_diff(target_idx), i));

        let all_names = src.names();
        let mut asset_entries: HashMap<String, String> = HashMap::new();
        for name in &all_names {
            if !name.ends_with('/')
                && let Some(key) = name.strip_prefix("assets/")
            {
                asset_entries.insert(key.to_owned(), name.clone());
            }
        }

        let mut pos = 0;
        while pos < order.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err(super::super::nsn::ERR_CANCELLED.into());
            }
            let mut batch_pages = Vec::with_capacity(BATCH_MAX_PAGES.min(order.len() - pos));
            let mut batch_assets = NotebookAssets::default();
            let mut batch_bytes = 0usize;

            while pos < order.len()
                && batch_pages.len() < BATCH_MAX_PAGES
                && batch_bytes < BATCH_MAX_BYTES
            {
                if cancel.load(Ordering::Relaxed) {
                    return Err(super::super::nsn::ERR_CANCELLED.into());
                }
                let pid = page_ids[order[pos]];
                pos += 1;
                let (page, bytes_used) = decode_single_page(src, format_version, pid)?;
                total_unpacked = total_unpacked.saturating_add(bytes_used);
                if total_unpacked > MAX_ARCHIVE_TOTAL_BYTES {
                    return Err("Archive exceeds 1024 MiB cumulative safety limit.".into());
                }
                batch_bytes = batch_bytes.saturating_add(bytes_used);

                // Fetch any assets needed by this page that haven't been loaded yet.
                let mut page_asset_keys = Vec::new();
                if let Some(ref k) = page.pdf_asset {
                    page_asset_keys.push(k.clone());
                } else if page.pdf_page_index.is_some() {
                    page_asset_keys.push("source.pdf".to_owned());
                }
                if let Some(ref k) = page.background_asset {
                    page_asset_keys.push(k.clone());
                }
                for im in &page.images {
                    page_asset_keys.push(im.asset_name.clone());
                }
                for key in page_asset_keys {
                    if !loaded_keys.contains(&key)
                        && let Some(entry_name) = asset_entries.get(&key)
                    {
                        let bytes = src
                            .read(entry_name)
                            .map_err(|e| format!("Asset {key}: {e}"))?;
                        total_unpacked = total_unpacked.saturating_add(bytes.len());
                        if total_unpacked > MAX_ARCHIVE_TOTAL_BYTES {
                            return Err("Archive exceeds 512 MiB cumulative safety limit.".into());
                        }
                        batch_bytes = batch_bytes.saturating_add(bytes.len());
                        loaded_keys.insert(key.clone());
                        batch_assets.files.insert(key, bytes);
                    }
                }
                batch_pages.push(page);
            }

            let more_pages = pos < order.len();
            if more_pages {
                if !on_batch(HydrationBatch {
                    pages: batch_pages,
                    assets: batch_assets,
                }) {
                    return Ok(());
                }
            } else {
                // Attach any remaining archive assets (e.g. unreferenced audio/attachments) on the final batch.
                for (key, entry_name) in &asset_entries {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(super::super::nsn::ERR_CANCELLED.into());
                    }
                    if !loaded_keys.contains(key) {
                        let bytes = src
                            .read(entry_name)
                            .map_err(|e| format!("Asset {key}: {e}"))?;
                        total_unpacked = total_unpacked.saturating_add(bytes.len());
                        if total_unpacked > MAX_ARCHIVE_TOTAL_BYTES {
                            return Err("Archive exceeds 512 MiB cumulative safety limit.".into());
                        }
                        loaded_keys.insert(key.clone());
                        batch_assets.files.insert(key.clone(), bytes);
                    }
                }
                let _ = on_batch(HydrationBatch {
                    pages: batch_pages,
                    assets: batch_assets,
                });
            }
        }
        Ok(())
    };

    if super::super::lock::is_locked_file(path) {
        let key = super::super::lock::key_for(path)
            .ok_or_else(|| super::super::lock::ERR_LOCKED.to_string())?;
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        if cancel.load(Ordering::Relaxed) {
            return Err(super::super::nsn::ERR_CANCELLED.into());
        }
        let plain = super::super::lock::open_with_key(&bytes, &key)?;
        if super::super::nsn::has_magic(&plain) {
            let mut a = super::super::nsn::NsnArchive::parse(plain)?;
            return run_on_src(&mut a);
        }
        let mut z = ZipSource(ZipArchive::new(Cursor::new(plain)).map_err(|e| e.to_string())?);
        return run_on_src(&mut z);
    }

    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut magic = [0u8; 8];
    let n = file.read(&mut magic).map_err(|e| e.to_string())?;
    if super::super::nsn::has_magic(&magic[..n]) {
        let mut nsn = super::super::nsn::NsnFile::open_cancellable(path, cancel)?;
        run_on_src(&mut nsn)
    } else {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut z = ZipSource(ZipArchive::new(file).map_err(|e| e.to_string())?);
        run_on_src(&mut z)
    }
}

/// Single-open progressive loader: opens & verifies the archive ONCE, emits the editable first
/// page immediately via `on_first_page`, and if more pages exist, hydrates remaining pages
/// without re-decoding the initial page.
pub fn load_notebook_progressive_cancellable(
    path: &Path,
    target_page_hint: Option<usize>,
    cancel: &std::sync::atomic::AtomicBool,
    mut on_first_page: impl FnMut(Notebook, NotebookAssets, Vec<Uuid>) -> bool,
) -> Result<Option<(Notebook, NotebookAssets)>, String> {
    let base_nb: std::cell::RefCell<Option<Notebook>> = std::cell::RefCell::new(None);
    let all_assets = std::cell::RefCell::new(NotebookAssets::default());
    let page_index: std::cell::RefCell<HashMap<Uuid, usize>> =
        std::cell::RefCell::new(HashMap::new());
    let mut had_more = false;
    load_notebook_progressive_batched_cancellable(
        path,
        target_page_hint,
        cancel,
        |nb, assets, unhydrated| {
            had_more = !unhydrated.is_empty();
            {
                let mut pidx = page_index.borrow_mut();
                for (idx, p) in nb.pages.iter().enumerate() {
                    pidx.insert(p.id, idx);
                }
            }
            if had_more {
                *base_nb.borrow_mut() = Some(nb.clone());
                let mut aa = all_assets.borrow_mut();
                for (k, v) in assets.files.iter() {
                    aa.files.insert(k.clone(), v.clone());
                }
            }
            on_first_page(nb, assets, unhydrated)
        },
        |batch| {
            if let Some(ref mut nb) = *base_nb.borrow_mut() {
                let pidx = page_index.borrow();
                for p in batch.pages {
                    if let Some(&idx) = pidx.get(&p.id) {
                        nb.pages[idx] = p;
                    }
                }
            }
            let mut aa = all_assets.borrow_mut();
            for (k, v) in batch.assets.files {
                if !aa.files.contains_key(&k) {
                    aa.files.insert(k, v);
                }
            }
            true
        },
    )?;
    if !had_more {
        return Ok(None);
    }
    Ok(base_nb.into_inner().map(|nb| (nb, all_assets.into_inner())))
}

/// Open a locked notebook with its password and keep the key for the session (so saves stay
/// encrypted). Works on unlocked files too, which are simply loaded.
pub fn unlock_notes_archive(
    path: &Path,
    password: &str,
) -> Result<(Notebook, NotebookAssets), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if !super::super::lock::is_locked_bytes(&bytes) {
        return load_notes_archive(path);
    }
    let (plain, key) = super::super::lock::open(&bytes, password)?;
    let loaded = load_from_bytes(plain)?;
    // Older versions of the app kept the history of a locked notebook readable.
    let (all, again) = (earlier(path), key.clone());
    if all.iter().any(|f| !super::super::lock::is_locked_file(f)) {
        std::thread::spawn(move || super::super::lock::reseal(&all, None, Some(&again)));
    }
    super::super::lock::remember_key(path, key);
    Ok(loaded)
}

/// The earlier versions of a notebook of the library, which share its lock.
fn earlier(path: &Path) -> Vec<PathBuf> {
    let kept = super::super::recovery::snapshots(path);
    let mut all: Vec<PathBuf> = kept.into_iter().map(|s| s.path).collect();
    let id = super::super::places::id_at(path);
    if let Some(id) = id.filter(|&id| notebook_archive_path(id) == path) {
        all.extend(crate::engine::snapshots::files(&app_data_dir(), id));
    }
    all
}

/// Protect an existing, unlocked notebook file with `password`.
pub fn lock_notes_archive(path: &Path, password: &str) -> Result<(), String> {
    lock_notes_archive_with(path, password, super::super::lock::KdfParams::STRONG)
}

pub(crate) fn lock_notes_archive_with(
    path: &Path,
    password: &str,
    params: super::super::lock::KdfParams,
) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if super::super::lock::is_locked_bytes(&bytes) {
        return Err("This notebook is already locked.".into());
    }
    let key = super::super::lock::new_key(password, params)?;
    let sealed = super::super::lock::seal(&bytes, &key)?;
    super::super::recovery::clear(path)
        .map_err(|error| format!("Could not clear plaintext recovery history: {error}"))?;
    write_atomically(path, &sealed)?;
    super::super::lock::reseal(&earlier(path), None, Some(&key));
    super::super::lock::remember_key(path, key);
    Ok(())
}

/// Remove password protection. Needs the current password (not just a loaded key), so an
/// unattended, already-unlocked app cannot be used to strip the lock without it.
pub fn remove_notes_lock(path: &Path, password: &str) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let (plain, key) = super::super::lock::open(&bytes, password)?;
    write_atomically(path, &plain)?;
    super::super::lock::reseal(&earlier(path), Some(&key), None);
    super::super::lock::forget_key(path);
    Ok(())
}

pub(crate) fn change_notes_password_with(
    path: &Path,
    old: &str,
    new: &str,
    params: super::super::lock::KdfParams,
) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let (plain, old_key) = super::super::lock::open(&bytes, old)?;
    let key = super::super::lock::new_key(new, params)?;
    let sealed = super::super::lock::seal(&plain, &key)?;
    write_atomically(path, &sealed)?;
    super::super::lock::reseal(&earlier(path), Some(&old_key), Some(&key));
    super::super::lock::remember_key(path, key);
    Ok(())
}

pub(super) fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    tmp.write_all(bytes).map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    // On Windows, antivirus or search indexers can briefly hold a sharing lock during rename.
    let mut pending = tmp;
    for delay_ms in [15u64, 30, 60] {
        match pending.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::PermissionDenied => {
                pending = e.file;
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    pending.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Where a notebook's entries are read from: a ZIP (`.notes`) or a `.notesysnote` container.
pub(super) trait EntrySource {
    fn names(&mut self) -> Vec<String>;
    fn read(&mut self, name: &str) -> Result<Vec<u8>, String>;
    fn size(&mut self, name: &str) -> Option<u64>;
}

pub(super) struct ZipSource<R: Read + std::io::Seek>(pub(super) ZipArchive<R>);

impl<R: Read + std::io::Seek> EntrySource for ZipSource<R> {
    fn names(&mut self) -> Vec<String> {
        crate::model::zip_names::all(&self.0).collect()
    }
    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
        let f = self.0.by_name(name).map_err(|e| e.to_string())?;
        let hint = f.size().min(16 * 1024 * 1024) as usize;
        let mut buf = Vec::with_capacity(hint);
        f.take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        if buf.len() as u64 > MAX_ENTRY_BYTES {
            return Err(format!(
                "Archive entry `{name}` exceeds 512 MiB safety limit."
            ));
        }
        Ok(buf)
    }
    fn size(&mut self, name: &str) -> Option<u64> {
        self.0.by_name(name).ok().map(|f| f.size())
    }
}

impl EntrySource for super::super::nsn::NsnArchive {
    fn names(&mut self) -> Vec<String> {
        super::super::nsn::NsnArchive::names(self).to_vec()
    }
    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        super::super::nsn::NsnArchive::read(self, name)
    }
    fn size(&mut self, name: &str) -> Option<u64> {
        self.size_of(name)
    }
}

impl EntrySource for super::super::nsn::NsnFile {
    fn names(&mut self) -> Vec<String> {
        super::super::nsn::NsnFile::names(self).to_vec()
    }
    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        super::super::nsn::NsnFile::read(self, name)
    }
    fn size(&mut self, name: &str) -> Option<u64> {
        self.size_of(name)
    }
}

pub(super) const MAX_ARCHIVE_ENTRIES: usize = 20_000;
pub(super) const MAX_NOTEBOOK_PAGES: usize = 10_000;
pub(super) const MAX_ARCHIVE_TOTAL_BYTES: usize = 1024 * 1024 * 1024;

pub(super) fn validate_archive_entry_path(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains('\0') {
        return Err("Invalid empty or NUL archive entry path.".into());
    }
    if name.starts_with('/') || name.starts_with('\\') || name.contains(':') {
        return Err(format!("Unsafe archive entry path `{name}`."));
    }
    if name.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(format!("Path traversal in archive entry `{name}`."));
    }
    Ok(())
}

pub(super) fn validate_archive_entries(names: &[String]) -> Result<(), String> {
    if names.len() > MAX_ARCHIVE_ENTRIES {
        return Err(format!(
            "Archive exceeds {MAX_ARCHIVE_ENTRIES} entry safety limit."
        ));
    }
    let mut seen = std::collections::HashSet::with_capacity(names.len());
    for name in names {
        validate_archive_entry_path(name)?;
        if !name.ends_with('/') && !seen.insert(name.as_str()) {
            return Err(format!("Duplicate archive entry `{name}`."));
        }
    }
    Ok(())
}

/// Open note bytes in whichever format they are (the first bytes tell).
pub(super) fn load_from_bytes(bytes: Vec<u8>) -> Result<(Notebook, NotebookAssets), String> {
    let never = std::sync::atomic::AtomicBool::new(false);
    load_from_bytes_cancellable(bytes, &never, None)
}

pub(super) fn load_from_bytes_cancellable(
    bytes: Vec<u8>,
    cancel: &std::sync::atomic::AtomicBool,
    skip_assets: Option<&std::collections::HashSet<String>>,
) -> Result<(Notebook, NotebookAssets), String> {
    if super::super::nsn::has_magic(&bytes) {
        let mut a = super::super::nsn::NsnArchive::parse(bytes)?;
        load_notes_from_source(&mut a, cancel, skip_assets)
    } else {
        load_notes_from_source(
            &mut ZipSource(ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?),
            cancel,
            skip_assets,
        )
    }
}

pub(super) fn load_from_file_cancellable(
    path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    skip_assets: Option<&std::collections::HashSet<String>>,
) -> Result<(Notebook, NotebookAssets), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut magic = [0u8; 8];
    let n = file.read(&mut magic).map_err(|e| e.to_string())?;
    if super::super::nsn::has_magic(&magic[..n]) {
        let mut nsn = super::super::nsn::NsnFile::open_cancellable(path, cancel)?;
        return load_notes_from_source(&mut nsn, cancel, skip_assets);
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    load_notes_from_source(
        &mut ZipSource(ZipArchive::new(file).map_err(|e| e.to_string())?),
        cancel,
        skip_assets,
    )
}

pub(super) fn decode_single_page(
    src: &mut dyn EntrySource,
    format_version: u32,
    id: Uuid,
) -> Result<(Page, usize), String> {
    let page_buf = src
        .read(&format!("pages/{id}.json"))
        .map_err(|e| format!("Page {id}: {e}"))?;
    let mut bytes_used = page_buf.len();
    let mut page: Page =
        serde_json::from_slice(&page_buf).map_err(|e| format!("Page {id}: {e}"))?;
    if !page.width_mm.is_finite()
        || page.width_mm <= 0.0
        || !page.height_mm.is_finite()
        || page.height_mm <= 0.0
    {
        page.width_mm = 210.0;
        page.height_mm = 297.0;
    }
    if page.id != id {
        return Err(format!("Invalid page identifier {id}"));
    }
    let ink_name = format!("pages/{id}.ink");
    if src.size(&ink_name).is_some() {
        let ink_buf = src
            .read(&ink_name)
            .map_err(|e| format!("Page {id} ink: {e}"))?;
        bytes_used = bytes_used.saturating_add(ink_buf.len());
        let decoded = super::super::nsn::decode_page_ink(&ink_buf)
            .map_err(|e| format!("Page {id} ink: {e}"))?;
        if decoded.len() != page.strokes.len() {
            return Err(format!("Page {id} ink stroke count mismatch"));
        }
        for (stroke, samples) in page.strokes.iter_mut().zip(decoded) {
            stroke.samples = std::sync::Arc::new(samples);
        }
        // Barrel rotation is an extra: whatever is wrong with it, the page still opens.
        let twist_name = format!("pages/{id}.twist");
        let most = super::super::nsn::max_twist_len(&page.strokes);
        if src.size(&twist_name).is_some_and(|n| n <= most)
            && let Ok(twist) = src.read(&twist_name)
        {
            bytes_used = bytes_used.saturating_add(twist.len());
            super::super::nsn::apply_page_twist(&twist, &mut page.strokes);
        }
    } else if format_version == 2 && !page.strokes.is_empty() {
        return Err(format!("Page {id} is missing its binary ink data"));
    }
    Ok((page, bytes_used))
}

#[allow(clippy::type_complexity)]
pub(super) fn load_first_page_with_meta(
    src: &mut dyn EntrySource,
    target_page_hint: Option<usize>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(Notebook, NotebookAssets, Vec<Uuid>, u32, Vec<Uuid>, usize), String> {
    use std::sync::atomic::Ordering;
    if cancel.load(Ordering::Relaxed) {
        return Err(super::super::nsn::ERR_CANCELLED.into());
    }
    let all_names = src.names();
    validate_archive_entries(&all_names)?;
    let manifest: ArchiveManifest =
        serde_json::from_slice(&src.read("manifest.json")?).map_err(|e| e.to_string())?;
    if !matches!(manifest.format_version, 1 | 2) {
        return Err(
            "Unsupported NoteTypeSys archive version. Update NoteTypeSys to open this notebook."
                .into(),
        );
    }
    if manifest.page_ids.is_empty() {
        return Err("Missing archive page list".into());
    }
    if manifest.page_ids.len() > MAX_NOTEBOOK_PAGES {
        return Err(format!(
            "Notebook exceeds {MAX_NOTEBOOK_PAGES} page safety limit."
        ));
    }
    let target_idx = target_page_hint
        .unwrap_or(0)
        .min(manifest.page_ids.len() - 1);
    let target_id = manifest.page_ids[target_idx];
    let (target_page, _) = decode_single_page(src, manifest.format_version, target_id)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(super::super::nsn::ERR_CANCELLED.into());
    }

    let mut needed_assets = std::collections::HashSet::new();
    if let Some(ref k) = target_page.pdf_asset {
        needed_assets.insert(k.clone());
    } else if target_page.pdf_page_index.is_some() {
        needed_assets.insert("source.pdf".to_owned());
    }
    if let Some(ref k) = target_page.background_asset {
        needed_assets.insert(k.clone());
    }
    for im in &target_page.images {
        needed_assets.insert(im.asset_name.clone());
    }

    let mut assets = NotebookAssets::default();
    let mut embedded: HashMap<Uuid, HashMap<String, Vec<u8>>> = HashMap::new();
    for name in src.names() {
        if cancel.load(Ordering::Relaxed) {
            return Err(super::super::nsn::ERR_CANCELLED.into());
        }
        if let Some(key) = name.strip_prefix("assets/") {
            if needed_assets.contains(key) {
                let bytes = src.read(&name).map_err(|e| format!("Asset {key}: {e}"))?;
                assets.files.insert(key.to_owned(), bytes);
            }
        } else if let Some(rest) = name.strip_prefix("brushes/")
            && let Some((id, file)) = rest.split_once('/')
            && let (Ok(id), true) = (
                Uuid::parse_str(id),
                matches!(file, "brush.json" | "shape.png" | "grain.png"),
            )
            && !super::super::brushes::contains(id)
            && src.size(&name).is_some_and(|n| n <= 32 * 1024 * 1024)
            && let Ok(bytes) = src.read(&name)
        {
            embedded
                .entry(id)
                .or_default()
                .insert(file.to_string(), bytes);
        }
    }
    for (id, files) in embedded {
        if let Some(b) = super::super::brushes::from_files(&files) {
            super::super::brushes::register_embedded(id, b);
        }
    }

    let mut pages = Vec::with_capacity(manifest.page_ids.len());
    let mut unhydrated = Vec::with_capacity(manifest.page_ids.len().saturating_sub(1));
    let mut seen = std::collections::HashSet::with_capacity(manifest.page_ids.len());
    let mut target_opt = Some(target_page);
    for (idx, &pid) in manifest.page_ids.iter().enumerate() {
        if !seen.insert(pid) {
            return Err(format!("Invalid page identifier {pid}"));
        }
        if idx == target_idx {
            if let Some(tp) = target_opt.take() {
                pages.push(tp);
            }
        } else {
            let mut stub = Page::new(
                manifest.default_size,
                manifest.default_template,
                manifest.default_theme,
            );
            stub.id = pid;
            pages.push(stub);
            unhydrated.push(pid);
        }
    }

    let format_version = manifest.format_version;
    let page_ids = manifest.page_ids;
    let nb = Notebook {
        id: manifest.id,
        title: manifest.title,
        kind: manifest.kind,
        workspace: manifest.workspace,
        folder_id: manifest.folder_id,
        cover: manifest.cover,
        default_size: manifest.default_size,
        default_template: manifest.default_template,
        default_theme: manifest.default_theme,
        scroll_direction: manifest.scroll_direction,
        layout_mode: manifest.layout_mode,
        favorite: manifest.favorite,
        trashed: manifest.trashed,
        created_at: manifest.created_at,
        modified_at: manifest.modified_at,
        tags: manifest.tags,
        is_pdf_document: manifest.is_pdf_document,
        revision: manifest.revision,
        flow_text: manifest.flow_text,
        flow_attrs: manifest.flow_attrs,
        flow_meta: manifest.flow_meta,
        page_setup: manifest.page_setup,
        outline: manifest.outline,
        audio_clips: manifest.audio_clips,
        deleted_pages: manifest.deleted_pages,
        layers: manifest.layers,
        active_layer_id: manifest.active_layer_id,
        focus_layer_id: manifest.focus_layer_id,
        language: manifest.language,
        frontmatter: manifest.frontmatter,
        yaml_raw: manifest.yaml_raw,
        databases: manifest.databases,
        page_icon: manifest.page_icon,
        page_cover: manifest.page_cover,
        page_subtitle: manifest.page_subtitle,
        word_data: manifest.word_data,
        cover_inscription: manifest.cover_inscription,
        pdf_form_values: manifest.pdf_form_values,
        pages,
    };

    Ok((nb, assets, unhydrated, format_version, page_ids, target_idx))
}

pub(super) fn load_notes_from_source(
    src: &mut dyn EntrySource,
    cancel: &std::sync::atomic::AtomicBool,
    skip_assets: Option<&std::collections::HashSet<String>>,
) -> Result<(Notebook, NotebookAssets), String> {
    use std::sync::atomic::Ordering;
    if cancel.load(Ordering::Relaxed) {
        return Err(super::super::nsn::ERR_CANCELLED.into());
    }
    let all_names = src.names();
    validate_archive_entries(&all_names)?;
    let manifest: ArchiveManifest =
        serde_json::from_slice(&src.read("manifest.json")?).map_err(|e| e.to_string())?;

    if !matches!(manifest.format_version, 1 | 2) {
        return Err(
            "Unsupported NoteTypeSys archive version. Update NoteTypeSys to open this notebook."
                .into(),
        );
    }
    if manifest.page_ids.is_empty() {
        return Err("Missing archive page list".into());
    }
    if manifest.page_ids.len() > MAX_NOTEBOOK_PAGES {
        return Err(format!(
            "Notebook exceeds {MAX_NOTEBOOK_PAGES} page safety limit."
        ));
    }
    let mut total_unpacked: usize = 0;
    let mut account_bytes = |n: usize| -> Result<(), String> {
        total_unpacked = total_unpacked.saturating_add(n);
        if total_unpacked > MAX_ARCHIVE_TOTAL_BYTES {
            Err("Archive exceeds 1024 MiB cumulative safety limit.".into())
        } else {
            Ok(())
        }
    };
    let mut pages = Vec::with_capacity(manifest.page_ids.len());
    let mut seen = std::collections::HashSet::with_capacity(manifest.page_ids.len());
    for id in &manifest.page_ids {
        if cancel.load(Ordering::Relaxed) {
            return Err(super::super::nsn::ERR_CANCELLED.into());
        }
        if !seen.insert(*id) {
            return Err(format!("Invalid page identifier {id}"));
        }
        let (page, bytes_used) = decode_single_page(src, manifest.format_version, *id)?;
        account_bytes(bytes_used)?;
        pages.push(page);
    }
    let mut assets = NotebookAssets::default();
    let mut embedded: HashMap<Uuid, HashMap<String, Vec<u8>>> = HashMap::new();
    for name in src.names() {
        if cancel.load(Ordering::Relaxed) {
            return Err(super::super::nsn::ERR_CANCELLED.into());
        }
        if name.ends_with('/') {
            continue;
        }
        if let Some(key) = name.strip_prefix("assets/") {
            if skip_assets.is_some_and(|skip| skip.contains(key)) {
                continue;
            }
            let bytes = src.read(&name).map_err(|e| format!("Asset {key}: {e}"))?;
            account_bytes(bytes.len())?;
            assets.files.insert(key.to_owned(), bytes);
        } else if let Some(rest) = name.strip_prefix("brushes/")
            && let Some((id, file)) = rest.split_once('/')
            && let (Ok(id), true) = (
                Uuid::parse_str(id),
                matches!(file, "brush.json" | "shape.png" | "grain.png"),
            )
            && !super::super::brushes::contains(id)
            && src.size(&name).is_some_and(|n| n <= 32 * 1024 * 1024)
            && let Ok(bytes) = src.read(&name)
        {
            embedded
                .entry(id)
                .or_default()
                .insert(file.to_string(), bytes);
        }
    }
    for (id, files) in embedded {
        if let Some(b) = super::super::brushes::from_files(&files) {
            super::super::brushes::register_embedded(id, b);
        }
    }

    let nb = Notebook {
        id: manifest.id,
        title: manifest.title,
        kind: manifest.kind,
        workspace: manifest.workspace,
        folder_id: manifest.folder_id,
        cover: manifest.cover,
        default_size: manifest.default_size,
        default_template: manifest.default_template,
        default_theme: manifest.default_theme,
        scroll_direction: manifest.scroll_direction,
        layout_mode: manifest.layout_mode,
        favorite: manifest.favorite,
        trashed: manifest.trashed,
        created_at: manifest.created_at,
        modified_at: manifest.modified_at,
        tags: manifest.tags,
        is_pdf_document: manifest.is_pdf_document,
        revision: manifest.revision,
        flow_text: manifest.flow_text,
        flow_attrs: manifest.flow_attrs,
        flow_meta: manifest.flow_meta,
        page_setup: manifest.page_setup,
        outline: manifest.outline,
        audio_clips: manifest.audio_clips,
        deleted_pages: manifest.deleted_pages,
        layers: manifest.layers,
        active_layer_id: manifest.active_layer_id,
        focus_layer_id: manifest.focus_layer_id,
        language: manifest.language,
        frontmatter: manifest.frontmatter,
        yaml_raw: manifest.yaml_raw,
        databases: manifest.databases,
        page_icon: manifest.page_icon,
        page_cover: manifest.page_cover,
        page_subtitle: manifest.page_subtitle,
        word_data: manifest.word_data,
        cover_inscription: manifest.cover_inscription,
        pdf_form_values: manifest.pdf_form_values,
        pages,
    };

    Ok((nb, assets))
}

/// Fast CPU rasterizer for generating `thumbnails/<uuid>.png`.
pub fn render_page_thumbnail_png(page: &Page, width_px: u32) -> Result<Vec<u8>, String> {
    let (w_mm, h_mm) = page.effective_dimensions_mm();
    let aspect = (h_mm / w_mm.max(1.0)).clamp(0.4, 2.5);
    let height_px = ((width_px as f32) * aspect).round().max(16.0) as u32;
    let bg = page.theme.bg_color();
    let img = ImageBuffer::from_pixel(width_px, height_px, Rgba([bg.r, bg.g, bg.b, 255]));
    ink_png(page, img)
}

/// The cover of a PDF: its page with the ink on top.
pub(super) fn render_pdf_cover_png(
    page: &Page,
    pdf: std::sync::Arc<Vec<u8>>,
    index: usize,
) -> Result<Vec<u8>, String> {
    let png = crate::engine::pdf_io::render_pdf_asset_thumb_png(pdf, index, 280)?;
    if page.strokes.is_empty() {
        return Ok(png);
    }
    let img = image::load_from_memory(&png).map_err(|e| e.to_string())?;
    ink_png(page, img.to_rgba8())
}

/// Draws the ink of a page over `img` and packs it as a PNG.
pub(super) fn ink_png(
    page: &Page,
    mut img: ImageBuffer<Rgba<u8>, Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let (w_mm, h_mm) = page.effective_dimensions_mm();
    let (width_px, height_px) = img.dimensions();
    let sx = width_px as f32 / w_mm.max(1.0);
    let sy = height_px as f32 / h_mm.max(1.0);

    // Draw simplified strokes onto the thumbnail. Each segment is clipped to the image first: a
    // corrupt or far-off-page point would otherwise make the line loop billions of times.
    let (wf, hf) = (width_px as f32, height_px as f32);
    for stroke in &page.strokes {
        let c = stroke.color;
        for w in stroke.samples.windows(2) {
            if let Some((x0, y0, x1, y1)) =
                clip_segment(w[0].x * sx, w[0].y * sy, w[1].x * sx, w[1].y * sy, wf, hf)
            {
                draw_bresenham(&mut img, x0, y0, x1, y1, [c.r, c.g, c.b, c.a]);
            }
        }
    }

    use image::ImageEncoder as _;
    let mut rgb = Vec::with_capacity((width_px * height_px * 3) as usize);
    for px in img.pixels() {
        rgb.extend_from_slice(&[px[0], px[1], px[2]]);
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(&rgb, width_px, height_px, image::ExtendedColorType::Rgb8)
    .map_err(|e| e.to_string())?;
    Ok(out)
}
