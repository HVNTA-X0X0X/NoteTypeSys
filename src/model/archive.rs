mod load;
mod write;

pub(crate) use load::*;
use write::*;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Utc};
use image::{ImageBuffer, Rgba};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::document::{
    AudioClip, CoverStyle, DocumentKind, Notebook, OutlineItem, Page, PaperSize, PaperTemplate,
    PaperTheme, ScrollDirection,
};
use super::library::{LibraryIndex, NotebookMeta};

/// Stored as `manifest.json` inside every `.notes` ZIP archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ArchiveManifest {
    pub format_version: u32,
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub kind: DocumentKind,
    #[serde(default = "default_ws")]
    pub workspace: String,
    pub folder_id: Option<Uuid>,
    pub cover: CoverStyle,
    pub default_size: PaperSize,
    pub default_template: PaperTemplate,
    pub default_theme: PaperTheme,
    pub scroll_direction: ScrollDirection,
    #[serde(default)]
    pub layout_mode: super::document::PageLayoutMode,
    pub favorite: bool,
    pub trashed: bool,
    pub created_at: DateTime<Utc>,
    pub modified_at: DateTime<Utc>,
    pub tags: Vec<String>,
    pub is_pdf_document: bool,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub flow_text: String,
    #[serde(default)]
    pub flow_attrs: crate::engine::richtext::AttrRuns,
    #[serde(default)]
    pub flow_meta: crate::engine::richtext::FlowMeta,
    #[serde(default)]
    pub page_setup: crate::engine::pagesetup::PageSetup,
    pub outline: Vec<OutlineItem>,
    pub audio_clips: Vec<AudioClip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted_pages: Vec<crate::model::document::DeletedPage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<crate::model::layers::DocLayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_layer_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_layer_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub frontmatter: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub yaml_raw: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<super::document::DatabaseSchema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_subtitle: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::engine::wordcraft::WordDocumentData::is_default"
    )]
    pub word_data: crate::engine::wordcraft::WordDocumentData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_inscription: Option<crate::model::document::CoverInscription>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub pdf_form_values: std::collections::BTreeMap<String, String>,
    pub page_ids: Vec<Uuid>,
}

impl Default for ArchiveManifest {
    fn default() -> Self {
        let now = Utc::now();
        Self {
            format_version: 1,
            id: Uuid::nil(),
            title: "Untitled".into(),
            kind: DocumentKind::Notebook,
            workspace: default_ws(),
            folder_id: None,
            cover: CoverStyle::Navy,
            default_size: PaperSize::A4,
            default_template: PaperTemplate::Blank,
            default_theme: PaperTheme::White,
            scroll_direction: ScrollDirection::Vertical,
            layout_mode: super::document::PageLayoutMode::Single,
            favorite: false,
            trashed: false,
            created_at: now,
            modified_at: now,
            tags: Vec::new(),
            is_pdf_document: false,
            revision: 1,
            flow_text: String::new(),
            flow_attrs: Vec::new(),
            flow_meta: Default::default(),
            page_setup: Default::default(),
            outline: Vec::new(),
            audio_clips: Vec::new(),
            deleted_pages: Vec::new(),
            layers: Vec::new(),
            active_layer_id: None,
            focus_layer_id: None,
            language: None,
            frontmatter: std::collections::BTreeMap::new(),
            yaml_raw: String::new(),
            databases: Vec::new(),
            page_icon: None,
            page_cover: None,
            page_subtitle: None,
            word_data: Default::default(),
            cover_inscription: None,
            pdf_form_values: std::collections::BTreeMap::new(),
            page_ids: Vec::new(),
        }
    }
}

fn default_ws() -> String {
    "Personal".into()
}

/// The binary files of a notebook, shared by reference: copying the map for the background saver
/// costs a pointer per file instead of the files themselves, and the saver can tell a file that has
/// not changed since its last save by identity.
#[derive(Debug, Clone, Default)]
pub struct AssetMap {
    inner: HashMap<String, std::sync::Arc<Vec<u8>>>,
    /// Optional on-disk archive path for on-demand streaming of untouched large assets (PDFs/images).
    backing_archive: Option<PathBuf>,
    /// Asset keys available inside `backing_archive` that have not yet been materialized into RAM.
    lazy_keys: std::collections::HashSet<String>,
}

impl AssetMap {
    pub fn insert(&mut self, name: String, bytes: Vec<u8>) -> Option<std::sync::Arc<Vec<u8>>> {
        self.lazy_keys.remove(&name);
        self.inner.insert(name, std::sync::Arc::new(bytes))
    }
    pub fn insert_arc(
        &mut self,
        name: String,
        bytes: std::sync::Arc<Vec<u8>>,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        self.lazy_keys.remove(&name);
        self.inner.insert(name, bytes)
    }
    pub fn set_backing_archive(
        &mut self,
        path: PathBuf,
        lazy_asset_keys: impl IntoIterator<Item = String>,
    ) {
        self.backing_archive = Some(path);
        for k in lazy_asset_keys {
            if !self.inner.contains_key(&k) {
                self.lazy_keys.insert(k);
            }
        }
    }
    /// Stream one lazy asset from the backing `.notes` archive on demand and cache it in RAM.
    pub fn materialize_lazy(&mut self, name: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        if let Some(a) = self.inner.get(name) {
            return Some(std::sync::Arc::clone(a));
        }
        if !self.lazy_keys.contains(name) {
            return None;
        }
        let path = self.backing_archive.as_ref()?;
        let file = File::open(path).ok()?;
        let mut zip = ZipArchive::new(file).ok()?;
        let entry_name = format!("assets/{name}");
        let entry = zip.by_name(&entry_name).ok()?;
        const MAX_LAZY_ASSET: u64 = 512 * 1024 * 1024;
        let mut buf = Vec::with_capacity(entry.size().min(4 * 1024 * 1024) as usize);
        entry.take(MAX_LAZY_ASSET + 1).read_to_end(&mut buf).ok()?;
        if buf.len() as u64 > MAX_LAZY_ASSET {
            return None;
        }
        let arc = std::sync::Arc::new(buf);
        self.lazy_keys.remove(name);
        self.inner
            .insert(name.to_owned(), std::sync::Arc::clone(&arc));
        Some(arc)
    }
    /// Evict an unmodified asset from RAM back to its lazy on-disk backing archive to reclaim memory.
    pub fn evict_to_lazy(&mut self, name: &str) -> bool {
        if self.backing_archive.is_some() && self.inner.remove(name).is_some() {
            self.lazy_keys.insert(name.to_owned());
            true
        } else {
            false
        }
    }
    pub fn get(&self, name: &str) -> Option<&Vec<u8>> {
        self.inner.get(name).map(|a| a.as_ref())
    }
    pub fn get_arc(&self, name: &str) -> Option<&std::sync::Arc<Vec<u8>>> {
        self.inner.get(name)
    }
    pub fn remove(&mut self, name: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        self.lazy_keys.remove(name);
        self.inner.remove(name)
    }
    pub fn contains_key(&self, name: &str) -> bool {
        self.inner.contains_key(name) || self.lazy_keys.contains(name)
    }
    pub fn len(&self) -> usize {
        self.inner.len() + self.lazy_keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty() && self.lazy_keys.is_empty()
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.inner.keys()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Vec<u8>)> {
        self.inner.iter().map(|(k, v)| (k, v.as_ref()))
    }
}

impl std::ops::Index<&str> for AssetMap {
    type Output = Vec<u8>;
    fn index(&self, name: &str) -> &Vec<u8> {
        &self.inner[name]
    }
}

impl Extend<(String, Vec<u8>)> for AssetMap {
    fn extend<T: IntoIterator<Item = (String, Vec<u8>)>>(&mut self, iter: T) {
        for (k, v) in iter {
            self.insert(k, v);
        }
    }
}

impl FromIterator<(String, Vec<u8>)> for AssetMap {
    fn from_iter<T: IntoIterator<Item = (String, Vec<u8>)>>(iter: T) -> Self {
        let mut m = AssetMap::default();
        m.extend(iter);
        m
    }
}

impl IntoIterator for AssetMap {
    type Item = (String, Vec<u8>);
    type IntoIter = std::vec::IntoIter<(String, Vec<u8>)>;
    fn into_iter(self) -> Self::IntoIter {
        self.inner
            .into_iter()
            .map(|(k, v)| {
                (
                    k,
                    std::sync::Arc::try_unwrap(v).unwrap_or_else(|a| (*a).clone()),
                )
            })
            .collect::<Vec<_>>()
            .into_iter()
    }
}

impl<'a> IntoIterator for &'a AssetMap {
    type Item = (&'a String, &'a Vec<u8>);
    type IntoIter = std::iter::Map<
        std::collections::hash_map::Iter<'a, String, std::sync::Arc<Vec<u8>>>,
        fn((&'a String, &'a std::sync::Arc<Vec<u8>>)) -> (&'a String, &'a Vec<u8>),
    >;
    fn into_iter(self) -> Self::IntoIter {
        fn deref<'a>(
            (k, v): (&'a String, &'a std::sync::Arc<Vec<u8>>),
        ) -> (&'a String, &'a Vec<u8>) {
            (k, v.as_ref())
        }
        self.inner.iter().map(deref as fn(_) -> _)
    }
}

/// Binary assets belonging to an open notebook (images, source.pdf, audio .wav).
#[derive(Debug, Clone, Default)]
pub struct NotebookAssets {
    /// Key is the filename inside `assets/`, e.g. `img_<uuid>.png`, `source.pdf`, `audio_<uuid>.wav`.
    pub files: AssetMap,
}

type AppDataDirCache = OnceLock<Mutex<Option<(Option<std::ffi::OsString>, PathBuf)>>>;

static APP_DATA_DIR: AppDataDirCache = OnceLock::new();

/// The folder was changed: look again.
pub fn forget_app_data_dir() {
    if let Some(cache) = APP_DATA_DIR.get()
        && let Ok(mut g) = cache.lock()
    {
        *g = None;
    }
}

/// Where NoteTypeSys keeps everything of the user's (notebooks, the library, brushes, the profile):
/// the folder chosen in Settings, otherwise `Documents\NoteTypeSys`. `NOTESYS_DATA_DIR` overrides
/// both (tests), as does being a portable copy.
pub fn app_data_dir() -> PathBuf {
    let env_val = super::storage::fixed().map(PathBuf::into_os_string);
    let mutex = APP_DATA_DIR.get_or_init(|| Mutex::new(None));
    if let Ok(g) = mutex.lock()
        && let Some((cached_env, cached_dir)) = g.as_ref()
        && *cached_env == env_val
    {
        return cached_dir.clone();
    }

    let chosen = match env_val {
        Some(_) => None,
        None => super::storage::record().map(|r| r.path),
    };
    let dir = match (&env_val, &chosen) {
        (Some(p), _) => PathBuf::from(p),
        (None, Some(p)) => p.clone(),
        (None, None) => usual_dir(),
    };
    // A chosen folder that is not there now must not come back as an empty one.
    if chosen.is_none() || dir.is_dir() {
        let _ = fs::create_dir_all(dir.join("notebooks"));
    }
    if let Ok(mut g) = mutex.lock() {
        *g = Some((env_val, dir.clone()));
    }
    dir
}

/// `Documents\NoteTypeSys`, with what older versions kept elsewhere.
fn usual_dir() -> PathBuf {
    let local_base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let local = local_base.join("NoteTypeSys");
    // One-time migration: the app was previously named FolioNotes and kept its data there.
    let legacy = local_base.join("FolioNotes");
    if !local.exists() && legacy.is_dir() {
        let _ = fs::rename(&legacy, &local);
    }
    let dir = dirs::document_dir().map_or_else(|| local.clone(), |d| d.join("NoteTypeSys"));
    // Older versions kept the library in the local app-data folder: copy it over once, leaving the
    // original untouched as a backup.
    if dir != local
        && !dir.join("library_index.json").exists()
        && local.join("library_index.json").exists()
    {
        let _ = copy_dir_all(&local, &dir);
    }
    dir
}

fn copy_dir_all(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else if !target.exists() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub fn library_index_path() -> PathBuf {
    app_data_dir().join("library_index.json")
}

/// The extension of NoteTypeSys' own note files.
pub const NATIVE_EXT: &str = "notesysnote";

/// Whether `path` is a `.notesysnote` file (it is then written in that container, not as a ZIP).
pub fn is_nsn_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(NATIVE_EXT))
}

/// Where a notebook lives: under its own name, see [`super::places`]. Before it has one, that is
/// `<id>.notesysnote`, or the older `<id>.notes` ZIP while it has not been converted yet
/// (password-protected notebooks stay in the old form until unlocked).
pub fn notebook_archive_path(id: Uuid) -> PathBuf {
    let dir = app_data_dir().join("notebooks");
    let named = super::places::of(&dir, id);
    if let Some(p) = named.as_ref().filter(|p| p.exists()) {
        return p.clone();
    }
    let native = dir.join(format!("{id}.{NATIVE_EXT}"));
    if native.exists() {
        return native;
    }
    let legacy = dir.join(format!("{id}.notes"));
    if legacy.exists() {
        return legacy;
    }
    named.unwrap_or(native)
}

/// Encode a notebook as a complete `.notesysnote` file in memory.
pub fn encode_notesysnote(nb: &Notebook, assets: &NotebookAssets) -> Result<Vec<u8>, String> {
    let mut w = super::nsn::NsnWriter::new(Vec::new())?;
    write_entries(
        &mut NsnSink(&mut w),
        SaveAttempt {
            path: Path::new(""),
            allow_local_draft: false,
        },
        nb,
        &assets.files,
        None,
        None,
        None,
    )?;
    w.finish()
}

/// Decode `.notesysnote` bytes. Fails cleanly on a foreign, truncated or altered file.
pub fn decode_notesysnote(bytes: &[u8]) -> Result<(Notebook, NotebookAssets), String> {
    if !super::nsn::has_magic(bytes) {
        return Err(
            "This is not a NoteTypeSys note (the file does not start with NSYSNOTE).".into(),
        );
    }
    load_from_bytes(bytes.to_vec())
}

/// Write `bytes` to `path` through a temporary file in the same folder, flushed to disk and then
/// renamed over the target, so a crash leaves either the old file or the new one, never half of one.
pub fn write_file_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomically(path, bytes)
}

/// Summary returned by [`compact_all_notebooks`] / [`compact_all_notebooks_in`].
#[derive(Debug, Clone, Copy, Default)]
pub struct CompactLibraryReport {
    pub files_compacted: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

/// Re-encode every unlocked `.notesysnote` in the user's notebooks folder into the latest
/// ultra-compact format (planar binary ink, deduplicated assets, best-of LZX/Deflate-9, RGB cover).
/// Replaces a file only when read-back verification succeeds and the new file is smaller.
pub fn compact_all_notebooks() -> CompactLibraryReport {
    compact_all_notebooks_in(&app_data_dir().join("notebooks"))
}

pub fn compact_all_notebooks_in(dir: &Path) -> CompactLibraryReport {
    let mut report = CompactLibraryReport::default();
    let Ok(entries) = fs::read_dir(dir) else {
        return report;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_nsn_path(&path) || super::lock::is_locked_file(&path) {
            continue;
        }
        let before = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if before == 0 {
            continue;
        }
        let Ok((nb, assets)) = load_notes_archive(&path) else {
            continue;
        };
        let Ok(tmp) = tempfile::NamedTempFile::new_in(dir) else {
            continue;
        };
        let tmp_path = tmp.path().with_extension(NATIVE_EXT);
        drop(tmp);
        let save_ok = save_notes_archive(&tmp_path, &nb, &assets).is_ok();
        let after = fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(u64::MAX);
        if save_ok
            && after < before
            && load_notes_archive(&tmp_path)
                .is_ok_and(|(back, _)| back.pages.len() == nb.pages.len())
            && fs::rename(&tmp_path, &path).is_ok()
        {
            report.files_compacted += 1;
            report.bytes_before = report.bytes_before.saturating_add(before);
            report.bytes_after = report.bytes_after.saturating_add(after);
        } else {
            let _ = fs::remove_file(&tmp_path);
        }
    }
    report
}

/// Convert every unlocked `.notes` ZIP in the notebooks folder to `.notesysnote`, once. The old file is
/// moved to `notebooks/legacy/` after the new one has been read back and checked. Returns how many
/// were converted.
pub fn migrate_legacy_notebooks() -> usize {
    migrate_legacy_notebooks_in(&app_data_dir().join("notebooks"))
}

pub fn migrate_legacy_notebooks_in(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut done = 0;
    for e in rd.filter_map(|e| e.ok()) {
        let old = e.path();
        if old
            .extension()
            .is_none_or(|x| !x.eq_ignore_ascii_case("notes"))
            || super::lock::is_locked_file(&old)
        {
            continue;
        }
        let new = old.with_extension(NATIVE_EXT);
        if new.exists() {
            continue;
        }
        let Ok((nb, assets)) = load_notes_archive(&old) else {
            continue;
        };
        let Ok(bytes) = encode_notesysnote(&nb, &assets) else {
            continue;
        };
        // Only replace the old file once the new one reads back with the same pages.
        let Ok((back, _)) = decode_notesysnote(&bytes) else {
            continue;
        };
        if back.pages.len() != nb.pages.len()
            || back.id != nb.id
            || write_atomically(&new, &bytes).is_err()
        {
            continue;
        }
        let legacy = dir.join("legacy");
        if fs::create_dir_all(&legacy).is_ok()
            && fs::rename(&old, legacy.join(old.file_name().unwrap_or_default())).is_ok()
        {
            done += 1;
        }
    }
    done
}

pub fn load_library_index() -> LibraryIndex {
    let path = library_index_path();
    if let Ok(data) = fs::read_to_string(&path)
        && let Ok(idx) = serde_json::from_str::<LibraryIndex>(&data)
    {
        return idx;
    }
    let idx = LibraryIndex::seed_defaults();
    let _ = save_library_index(&idx);
    idx
}

pub fn save_library_index(index: &LibraryIndex) -> Result<(), String> {
    save_library_index_to(&library_index_path(), index)
}

pub fn save_library_index_to(path: &Path, index: &LibraryIndex) -> Result<(), String> {
    let path = path.to_path_buf();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string(index).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))
        .map_err(|e| e.to_string())?;
    tmp.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Stands between the pages of a notebook in its saved text.
pub const PAGE: char = '\u{c}';

pub fn build_notebook_meta(nb: &Notebook, file_size_bytes: u64) -> NotebookMeta {
    let locked = super::lock::is_protected(&notebook_archive_path(nb.id));
    let mut bookmarked_pages = Vec::new();
    let mut corpus = String::new();
    if !nb.flow_text.is_empty() {
        corpus.push_str(&nb.flow_text);
        corpus.push('\n');
        corpus.push_str(&nb.word_data.table_text());
    }
    let property_tags = nb
        .frontmatter
        .get("tags")
        .into_iter()
        .flat_map(|value| value.split([',', ' ']));
    for tag in nb.tags.iter().map(String::as_str).chain(property_tags) {
        let tag = tag.trim().trim_start_matches('#');
        if !tag.is_empty() {
            corpus.push_str(" #");
            corpus.push_str(tag);
        }
    }
    corpus.push('\n');
    for (idx, p) in nb.pages.iter().enumerate() {
        if p.bookmarked {
            bookmarked_pages.push(idx);
        }
        // One mark for each page, also for an empty one, so that a hit knows its page.
        corpus.push(PAGE);
        corpus.push_str(&p.searchable_text());
    }
    for body in nb
        .databases
        .iter()
        .flat_map(|database| database.rows.iter().map(|row| &row.body))
    {
        corpus.push('\n');
        corpus.push_str(body);
    }
    NotebookMeta {
        id: nb.id,
        title: nb.title.clone(),
        kind: nb.kind,
        workspace: nb.workspace.clone(),
        folder_id: nb.folder_id,
        cover: nb.cover,
        default_size: nb.default_size,
        default_template: nb.default_template,
        default_theme: nb.default_theme,
        page_count: nb.pages.len(),
        bookmarked_pages,
        favorite: nb.favorite,
        trashed: nb.trashed,
        is_pdf_document: nb.is_pdf_document,
        created_at: nb.created_at,
        modified_at: nb.modified_at,
        file_size_bytes,
        tags: nb.tags.clone(),
        // The library index is plaintext on disk: a locked notebook contributes no text to it.
        search_corpus: if locked { String::new() } else { corpus },
        locked,
        pos: None,
        file: None,
    }
}

/// Test hook: a save of this exact path fails part-way through (after the first page).
#[cfg(test)]
pub(crate) static INJECT_FAILURE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<PathBuf>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

/// Save a notebook and all embedded assets into a self-contained `.notes` ZIP file.
pub fn save_notes_archive(
    path: &Path,
    nb: &Notebook,
    assets: &NotebookAssets,
) -> Result<u64, String> {
    write_archive(path, nb, &assets.files, false, None, None)
}

/// Same as [`save_notes_archive_incremental`], also using `known_pages` to skip JSON serialization
/// and CRC32 hashing of unmodified pages via O(1)/pointer equality checks.
pub fn save_notes_archive_incremental_with_pages(
    path: &Path,
    nb: &Notebook,
    assets: &AssetMap,
    known: Option<&AssetMap>,
    known_pages: Option<&HashMap<Uuid, Page>>,
) -> Result<u64, String> {
    write_archive(path, nb, assets, true, known, known_pages)
}

fn is_already_compressed(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".png", ".jpg", ".jpeg", ".webp", ".pdf", ".mp3", ".ogg", ".m4a", ".zip", ".notes",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn page_structurally_equal(a: &Page, b: &Page) -> bool {
    use super::ink::Stroke;
    use std::sync::Arc;
    // Every field is named, so that a new one cannot be forgotten: a page taken for unchanged is
    // not written.
    macro_rules! same {
        ($($field:ident)*; $($other:ident)*) => {{
            let Page { $($field: _,)* $($other: _,)* } = a;
            true $(&& a.$field == b.$field)*
        }};
    }
    let strokes = |a: &Stroke, b: &Stroke| {
        macro_rules! same_stroke {
            ($($field:ident)*; $($other:ident)*) => {{
                let Stroke { $($field: _,)* $($other: _,)* } = a;
                true $(&& a.$field == b.$field)*
            }};
        }
        same_stroke!(id tool color base_width_mm z_layer pencil_grade brush audio_clip_id audio_offset_ms group_id layer_id dash fill; samples aabb)
            && Arc::ptr_eq(&a.samples, &b.samples)
    };
    a.strokes.len() == b.strokes.len()
        && Arc::ptr_eq(&a.pdf_text_spans, &b.pdf_text_spans)
        && Arc::ptr_eq(&a.pdf_links, &b.pdf_links)
        && same!(blocks parent_page_id collapsed id width_mm height_mm rotation_deg template paper_look theme bookmarked pdf_page_index pdf_asset background_asset shapes text_boxes images tape_strips connector_links math_results sticky_notes recognized_ink ocr_spans text_markups pdf_text_overrides hyperlinks scale scale_viewports measurements margin_fill crop_margins_mm watermarks redactions canvas_notations smart_fields dirty_gen ink_rev shape_rev; strokes pdf_text_spans pdf_links)
        && a.strokes.iter().zip(&b.strokes).all(|(a, b)| strokes(a, b))
}

/// The entries of the archive already on disk, for copying them across unchanged.
struct PrevArchive {
    zip: ZipArchive<File>,
    /// name -> (crc32 of the content, content length, position in the archive)
    index: HashMap<String, (u32, u64, usize)>,
}

impl PrevArchive {
    fn open(path: &Path) -> Option<Self> {
        let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
        let mut index = HashMap::with_capacity(zip.len());
        for i in 0..zip.len() {
            let e = zip.by_index_raw(i).ok()?;
            index.insert(
                crate::model::zip_names::text(e.name(), e.name_raw()),
                (e.crc32(), e.size(), i),
            );
        }
        Some(Self { zip, index })
    }

    fn same(&self, name: &str, crc: u32, len: u64) -> bool {
        self.index
            .get(name)
            .is_some_and(|(c, l, _)| *c == crc && *l == len)
    }

    fn len_of(&self, name: &str) -> Option<u64> {
        self.index.get(name).map(|e| e.1)
    }

    /// Copy `name` across without decompressing it. `Ok(false)` when the old file has no such entry.
    fn copy<W: Write + std::io::Seek>(
        &mut self,
        name: &str,
        out: &mut ZipWriter<W>,
    ) -> Result<bool, String> {
        let Some(&(_, _, i)) = self.index.get(name) else {
            return Ok(false);
        };
        let entry = self.zip.by_index_raw(i).map_err(|e| e.to_string())?;
        out.raw_copy_file(entry).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// What the notebook is being written into: a ZIP (`.notes`) or a `.notesysnote` container.
trait EntrySink {
    fn is_nsn(&self) -> bool {
        false
    }
    fn put(&mut self, name: &str, data: &[u8], compress: bool) -> Result<(), String>;
    /// Like `put`, for a page that is ready.
    fn put_ready(&mut self, name: &str, entry: &write::Ready) -> Result<(), String> {
        self.put(name, &entry.data, true)
    }
    /// Copy `name` from the previous file unchanged. `Ok(false)` when it cannot be (no such entry, or
    /// the previous file is in the other format).
    fn copy_prev(&mut self, prev: &mut Prev, name: &str) -> Result<bool, String>;
}

struct ZipSink<'a, W: Write + std::io::Seek>(&'a mut ZipWriter<W>);

impl<W: Write + std::io::Seek> EntrySink for ZipSink<'_, W> {
    fn put(&mut self, name: &str, data: &[u8], compress: bool) -> Result<(), String> {
        let m = if compress {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        self.0
            .start_file(name, SimpleFileOptions::default().compression_method(m))
            .map_err(|e| e.to_string())?;
        self.0.write_all(data).map_err(|e| e.to_string())
    }
    fn copy_prev(&mut self, prev: &mut Prev, name: &str) -> Result<bool, String> {
        match prev {
            Prev::Zip(p) => p.copy(name, self.0),
            Prev::Nsn(_) => Ok(false),
        }
    }
}

struct NsnSink<'a, W: Write>(&'a mut super::nsn::NsnWriter<W>);

impl<W: Write> EntrySink for NsnSink<'_, W> {
    fn is_nsn(&self) -> bool {
        true
    }
    fn put(&mut self, name: &str, data: &[u8], compress: bool) -> Result<(), String> {
        self.0.put(name, data, compress)
    }
    fn put_ready(&mut self, name: &str, entry: &write::Ready) -> Result<(), String> {
        match &entry.packed {
            Some(packed) => self.0.put_packed(name, &entry.data, packed),
            None => self.put(name, &entry.data, true),
        }
    }
    fn copy_prev(&mut self, prev: &mut Prev, name: &str) -> Result<bool, String> {
        match prev {
            Prev::Nsn(p) => match p.raw(name) {
                Some(raw) => self.0.put_raw(name, &raw).map(|_| true),
                None => Ok(false),
            },
            Prev::Zip(_) => Ok(false),
        }
    }
}

/// The previous save of the same file, in whichever format it is in.
enum Prev {
    Zip(PrevArchive),
    Nsn(super::nsn::NsnPrev),
}

impl Prev {
    /// Only a previous file in the format being written is useful.
    fn open(path: &Path, writing_nsn: bool) -> Option<Prev> {
        let mut magic = [0u8; 8];
        File::open(path).ok()?.read_exact(&mut magic).ok()?;
        let is_nsn = super::nsn::has_magic(&magic);
        match (is_nsn, writing_nsn) {
            (true, true) => super::nsn::NsnPrev::open(path).map(Prev::Nsn),
            (false, false) => PrevArchive::open(path).map(Prev::Zip),
            _ => None,
        }
    }
    fn same(&self, name: &str, crc: u32, len: u64) -> bool {
        match self {
            Prev::Zip(p) => p.same(name, crc, len),
            Prev::Nsn(p) => p.fingerprint(name) == Some((crc, len)),
        }
    }
    fn len_of(&self, name: &str) -> Option<u64> {
        match self {
            Prev::Zip(p) => p.len_of(name),
            Prev::Nsn(p) => p.fingerprint(name).map(|f| f.1),
        }
    }
}

/// Fast manifest-only metadata patch for `.notesysnote` archives.
///
/// Reads ONLY `manifest.json`, applies `patch`, and copies every remaining entry (pages, ink
/// blobs, thumbnails, and multi-megabyte PDFs) verbatim via `NsnWriter::put_raw` without
/// decompressing or re-encoding them. Falls back to full load/save for legacy `.notes` ZIPs.
/// Refuses locked archives safely (returning `Ok(0)`).
pub fn patch_notes_archive_manifest(
    path: &Path,
    patch: impl FnOnce(&mut ArchiveManifest),
) -> Result<u64, String> {
    if super::lock::is_locked_file(path) {
        return Ok(0);
    }
    if is_nsn_path(path)
        && let Some(mut prev) = super::nsn::NsnPrev::open(path)
        && let Some(m_bytes) = prev.read("manifest.json")
        && let Ok(mut manifest) = serde_json::from_slice::<ArchiveManifest>(&m_bytes)
    {
        patch(&mut manifest);
        manifest.modified_at = Utc::now();
        manifest.revision = manifest.revision.saturating_add(1);
        let new_manifest_bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;

        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        {
            let bw = BufWriter::with_capacity(
                256 * 1024,
                tmp.as_file_mut().try_clone().map_err(|e| e.to_string())?,
            );
            let mut w = super::nsn::NsnWriter::new_default(bw)?;
            w.put("manifest.json", &new_manifest_bytes, true)?;
            for name in prev.entry_names() {
                if name == "manifest.json" {
                    continue;
                }
                if let Some(raw) = prev.raw(&name) {
                    w.put_raw(&name, &raw)?;
                }
            }
            let mut bw = w.finish()?;
            bw.flush().map_err(|e| e.to_string())?;
        }
        drop(prev);
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(path).map_err(|e| e.to_string())?;
        return Ok(fs::metadata(path).map(|m| m.len()).unwrap_or(0));
    }

    // Fallback for legacy `.notes` ZIP files.
    let (mut nb, assets) = load_notes_archive(path)?;
    let mut manifest = ArchiveManifest {
        format_version: 2,
        id: nb.id,
        title: nb.title.clone(),
        kind: nb.kind,
        workspace: nb.workspace.clone(),
        folder_id: nb.folder_id,
        cover: nb.cover,
        default_size: nb.default_size,
        default_template: nb.default_template,
        default_theme: nb.default_theme,
        scroll_direction: nb.scroll_direction,
        layout_mode: nb.layout_mode,
        favorite: nb.favorite,
        trashed: nb.trashed,
        created_at: nb.created_at,
        modified_at: nb.modified_at,
        tags: nb.tags.clone(),
        is_pdf_document: nb.is_pdf_document,
        revision: nb.revision,
        flow_text: nb.flow_text.clone(),
        flow_attrs: nb.flow_attrs.clone(),
        flow_meta: nb.flow_meta,
        page_setup: nb.page_setup.clone(),
        outline: nb.outline.clone(),
        audio_clips: nb.audio_clips.clone(),
        deleted_pages: nb.deleted_pages.clone(),
        layers: nb.layers.clone(),
        active_layer_id: nb.active_layer_id,
        focus_layer_id: nb.focus_layer_id,
        language: nb.language.clone(),
        frontmatter: nb.frontmatter.clone(),
        yaml_raw: nb.yaml_raw.clone(),
        databases: nb.databases.clone(),
        page_icon: nb.page_icon.clone(),
        page_cover: nb.page_cover.clone(),
        page_subtitle: nb.page_subtitle.clone(),
        word_data: nb.word_data.clone(),
        cover_inscription: nb.cover_inscription.clone(),
        pdf_form_values: nb.pdf_form_values.clone(),
        page_ids: nb.pages.iter().map(|p| p.id).collect(),
    };
    patch(&mut manifest);
    nb.id = manifest.id;
    nb.title = manifest.title;
    nb.kind = manifest.kind;
    nb.workspace = manifest.workspace;
    nb.folder_id = manifest.folder_id;
    nb.cover = manifest.cover;
    nb.favorite = manifest.favorite;
    nb.trashed = manifest.trashed;
    nb.tags = manifest.tags;
    nb.touch();
    save_notes_archive(path, &nb, &assets)
}

/// Load a notebook and its binary assets from a `.notes` / `.notesysnote` archive.
pub fn load_notes_archive(path: &Path) -> Result<(Notebook, NotebookAssets), String> {
    let never = std::sync::atomic::AtomicBool::new(false);
    load_notes_archive_cancellable(path, &never)
}

/// Cancellable full notebook load: checks `cancel` during SHA-256 verification, page decoding,
/// and asset loading so cancelled opens stop worker CPU/RAM work immediately.
pub fn load_notes_archive_cancellable(
    path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(Notebook, NotebookAssets), String> {
    load_notes_archive_skip_assets_cancellable(path, cancel, None)
}

fn load_notes_archive_skip_assets_cancellable(
    path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    skip_assets: Option<&std::collections::HashSet<String>>,
) -> Result<(Notebook, NotebookAssets), String> {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(super::nsn::ERR_CANCELLED.into());
    }
    if super::lock::is_locked_file(path) {
        let key = super::lock::key_for(path).ok_or_else(|| super::lock::ERR_LOCKED.to_string())?;
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(super::nsn::ERR_CANCELLED.into());
        }
        let plain = super::lock::open_with_key(&bytes, &key)?;
        return load_from_bytes_cancellable(plain, cancel, skip_assets);
    }
    load_from_file_cancellable(path, cancel, skip_assets)
}

/// Explicit authoritative document-open lifecycle states (P0.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OpenStage {
    Queued = 0,
    Reading = 1,
    Validating = 2,
    Initializing = 3,
    Ready = 4,
    Failed = 5,
    Cancelled = 6,
}

impl OpenStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Reading => "reading",
            Self::Validating => "validating",
            Self::Initializing => "initializing",
            Self::Ready => "ready",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Queued,
            1 => Self::Reading,
            2 => Self::Validating,
            3 => Self::Initializing,
            4 => Self::Ready,
            5 => Self::Failed,
            _ => Self::Cancelled,
        }
    }
}

/// Typed error categories returned by the authoritative notebook opener (P0.1 / P0.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveOpenErrorCode {
    Locked,
    Cancelled,
    Io,
    MalformedArchive,
    UnsupportedVersion,
    LimitExceeded,
    IdMismatch,
    Internal,
}

/// Typed, stage-aware archive open failure (safe metadata only; never logs document contents/secrets).
#[derive(Debug, Clone)]
pub struct ArchiveOpenError {
    pub stage: OpenStage,
    pub code: ArchiveOpenErrorCode,
    pub message: String,
    pub file_size_bytes: Option<u64>,
}

impl std::fmt::Display for ArchiveOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.file_size_bytes {
            Some(sz) => write!(
                f,
                "[{}] {} ({} bytes)",
                self.stage.as_str(),
                self.message,
                sz
            ),
            None => write!(f, "[{}] {}", self.stage.as_str(), self.message),
        }
    }
}

impl ArchiveOpenError {
    fn from_msg(stage: OpenStage, message: String, file_size_bytes: Option<u64>) -> Self {
        let code = if message == super::lock::ERR_LOCKED {
            ArchiveOpenErrorCode::Locked
        } else if message == super::nsn::ERR_CANCELLED {
            ArchiveOpenErrorCode::Cancelled
        } else if message.contains("Unsupported NoteTypeSys archive version") {
            ArchiveOpenErrorCode::UnsupportedVersion
        } else if message.contains("safety limit") {
            ArchiveOpenErrorCode::LimitExceeded
        } else if message.contains("Archive ID mismatch") {
            ArchiveOpenErrorCode::IdMismatch
        } else {
            ArchiveOpenErrorCode::MalformedArchive
        };
        Self {
            stage,
            code,
            message,
            file_size_bytes,
        }
    }
}

thread_local! {
    /// Authoritative notebook opens made on this thread (used by the P0.4 single-pass tests). Per
    /// thread, so tests running in parallel that also open notebooks cannot skew the count.
    pub static ARCHIVE_AUTHORITATIVE_OPEN_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Clip a segment to the `w` x `h` pixel rectangle (Liang–Barsky). None when it misses the image
/// or a coordinate is not finite.
fn clip_segment(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    w: f32,
    h: f32,
) -> Option<(i32, i32, i32, i32)> {
    let (dx, dy) = (x1 - x0, y1 - y0);
    if !(x0.is_finite() && y0.is_finite() && dx.is_finite() && dy.is_finite()) {
        return None;
    }
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (p, q) in [
        (-dx, x0),
        (dx, (w - 1.0) - x0),
        (-dy, y0),
        (dy, (h - 1.0) - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                t0 = t0.max(r);
            } else {
                if r < t0 {
                    return None;
                }
                t1 = t1.min(r);
            }
        }
    }
    Some((
        (x0 + t0 * dx).round() as i32,
        (y0 + t0 * dy).round() as i32,
        (x0 + t1 * dx).round() as i32,
        (y0 + t1 * dy).round() as i32,
    ))
}

fn draw_bresenham(
    img: &mut ImageBuffer<Rgba<u8>, Vec<u8>>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    rgba: [u8; 4],
) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let alpha = rgba[3] as f32 / 255.0;

    loop {
        if x0 >= 0 && x0 < w && y0 >= 0 && y0 < h {
            let px = img.get_pixel_mut(x0 as u32, y0 as u32);
            px[0] = ((rgba[0] as f32 * alpha) + (px[0] as f32 * (1.0 - alpha))) as u8;
            px[1] = ((rgba[1] as f32 * alpha) + (px[1] as f32 * (1.0 - alpha))) as u8;
            px[2] = ((rgba[2] as f32 * alpha) + (px[2] as f32 * (1.0 - alpha))) as u8;
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// PNG bytes of a notebook's first-page thumbnail (stored in the archive), for library previews.
pub fn load_first_thumbnail_png(id: Uuid) -> Option<Vec<u8>> {
    let path = notebook_archive_path(id);
    // A locked notebook never shows its content in the library; the card draws a lock instead.
    if super::lock::is_locked_file(&path) {
        return None;
    }
    let first_of = |manifest: &[u8]| -> Option<String> {
        let m: serde_json::Value = serde_json::from_slice(manifest).ok()?;
        Some(
            m.get("page_ids")?
                .as_array()?
                .first()?
                .as_str()?
                .to_string(),
        )
    };
    if is_nsn_path(&path) {
        // Read just the two entries needed, without checking the whole file.
        let mut nsn = super::nsn::NsnPrev::open(&path)?;
        let first = first_of(&nsn.read("manifest.json")?)?;
        return nsn.read(&format!("thumbnails/{first}.png"));
    }
    let file = fs::File::open(path).ok()?;
    let mut zip = ZipSource(zip::ZipArchive::new(file).ok()?);
    let first = first_of(&zip.read("manifest.json").ok()?)?;
    zip.read(&format!("thumbnails/{first}.png")).ok()
}

#[cfg(test)]
/// As [`save_notes_archive`], but entries that did not change since the file on disk was written
/// (pages, their thumbnails, images, the source PDF) are copied across still compressed instead of
/// being serialized, rendered and deflated again. `known` is the asset map as of the previous save,
/// letting unchanged files be recognised by identity without hashing them. The result is the same
/// file format; a locked notebook is simply rewritten in full.
pub fn save_notes_archive_incremental(
    path: &Path,
    nb: &Notebook,
    assets: &AssetMap,
    known: Option<&AssetMap>,
) -> Result<u64, String> {
    write_archive(path, nb, assets, true, known, None)
}

#[cfg(test)]
mod archive_validation_tests;

#[cfg(test)]
mod lock_tests;

#[cfg(test)]
mod brush_embed_tests;

#[cfg(test)]
mod notesysnote_tests;

#[cfg(test)]
mod unchanged_tests {
    use super::*;

    #[test]
    fn a_page_is_only_taken_for_unchanged_when_it_is() {
        let nb = Notebook::new(
            "x",
            None,
            crate::model::document::CoverStyle::Bright,
            crate::model::document::PaperSize::A4,
            crate::model::document::PaperTemplate::Blank,
            crate::model::document::PaperTheme::White,
        );
        let mut old = nb.pages[0].clone();
        old.text_boxes.push(crate::model::ink::TextBox::default());
        assert!(page_structurally_equal(&old, &old.clone()));
        let changes: [fn(&mut Page); 4] = [
            |p| p.paper_look = p.paper_look.wrapping_add(1),
            |p| p.crop_margins_mm = Some([5.0; 4]),
            |p| p.text_boxes[0].text.push('a'),
            |p| p.pdf_text_spans = std::sync::Arc::new(Vec::new()),
        ];
        for (i, change) in changes.iter().enumerate() {
            let mut new = old.clone();
            change(&mut new);
            assert!(!page_structurally_equal(&old, &new), "{i}");
        }
    }
}
