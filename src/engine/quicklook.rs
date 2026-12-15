//! Pure-Rust QuickLook preview engine modeled on `QL-Win/QuickLook`'s `IViewer` + `ContextObject`
//! + priority-ordered `PluginManager` architecture.
//!
//! Every file/document preview executes strictly off the UI thread on [`crate::engine::job_pool::JobPool`]
//! with cooperative [`CancelToken`] cancellation so pressing Spacebar never freezes the frame loop.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

use crate::engine::job_pool::CancelToken;
use crate::model::archive::NotebookAssets;
use crate::model::document::Notebook;

/// What QuickLook is previewing: either a NoteTypeSys library item or an arbitrary local filesystem path.
#[derive(Clone, Debug)]
pub enum QuickLookTarget {
    Notebook {
        id: Uuid,
        title: String,
        path: PathBuf,
    },
    FilePath(PathBuf),
}

impl QuickLookTarget {
    pub fn display_title(&self) -> String {
        match self {
            Self::Notebook { title, .. } => title.clone(),
            Self::FilePath(p) => p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Quick Look")
                .to_owned(),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Notebook { path, .. } => path.as_path(),
            Self::FilePath(p) => p.as_path(),
        }
    }
}

/// Runtime metadata negotiated during `QuickLookViewer::prepare` (mirrors `ContextObject.cs`).
#[derive(Clone, Debug)]
pub struct QuickLookContext {
    pub title: String,
    pub viewer_name: &'static str,
    pub preferred_size: [f32; 2],
    pub can_resize: bool,
    pub is_busy: bool,
    pub subtitle: String,
}

impl Default for QuickLookContext {
    fn default() -> Self {
        Self {
            title: "Quick Look".to_owned(),
            viewer_name: "Metadata",
            preferred_size: [760.0, 640.0],
            can_resize: true,
            is_busy: true,
            subtitle: String::new(),
        }
    }
}

/// Decoded, render-ready preview payload delivered to the UI thread.
pub enum QuickLookPayload {
    Notebook {
        notebook: Arc<Notebook>,
        assets: Arc<NotebookAssets>,
        partial: bool,
    },
    Image {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        info: String,
    },
    Text {
        language: String,
        lines: Vec<String>,
        truncated: bool,
    },
    CsvTable {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        total_rows_seen: usize,
        truncated: bool,
    },
    ArchiveList {
        entries: Vec<(String, u64, u64)>,
        total_uncompressed: u64,
        total_compressed: u64,
    },
    Metadata {
        kind: String,
        rows: Vec<(String, String)>,
    },
}

/// Pure-Rust equivalent of `QL-Win/QuickLook`'s `IViewer` plugin interface.
pub trait QuickLookViewer: Send + Sync {
    /// Higher priority wins when multiple viewers can handle the same target.
    fn priority(&self) -> i32;
    /// Short human-readable viewer badge shown in the QuickLook titlebar.
    fn name(&self) -> &'static str;
    /// Fast magic-byte / extension check (runs before spawning heavy decode).
    fn can_handle(&self, target: &QuickLookTarget) -> bool;
    /// Lightweight preparation before window presentation (never blocks on heavy I/O).
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext);
    /// Off-thread decoding invoked on `JobPool::global().spawn_interactive(...)`.
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String>;
}

/// Priority-ordered registry of pure-Rust QuickLook viewers (mirrors `PluginManager.cs`).
pub struct QuickLookRegistry {
    viewers: Vec<Box<dyn QuickLookViewer>>,
}

impl Default for QuickLookRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl QuickLookRegistry {
    pub fn builtin() -> Self {
        let mut viewers: Vec<Box<dyn QuickLookViewer>> = vec![
            Box::new(NoteSysArchiveViewer),
            Box::new(ImageViewer),
            Box::new(CsvTableViewer),
            Box::new(JsonPrettyViewer),
            Box::new(ArchiveZipViewer),
            Box::new(TextCodeViewer),
            Box::new(BinaryHexViewer),
            Box::new(GenericMetadataViewer),
        ];
        viewers.sort_by_key(|v| std::cmp::Reverse(v.priority()));
        Self { viewers }
    }

    pub fn find_viewer(&self, target: &QuickLookTarget) -> &dyn QuickLookViewer {
        self.viewers
            .iter()
            .find(|v| v.can_handle(target))
            .map(|v| v.as_ref())
            .unwrap_or(&GenericMetadataViewer)
    }
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

// ---- Built-in Viewer 1: NoteTypeSys Archive Viewer (Priority 100) -----------------------------------

struct NoteSysArchiveViewer;

impl QuickLookViewer for NoteSysArchiveViewer {
    fn priority(&self) -> i32 {
        100
    }
    fn name(&self) -> &'static str {
        "NoteTypeSys Document"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        match target {
            QuickLookTarget::Notebook { .. } => true,
            QuickLookTarget::FilePath(p) => {
                matches!(ext_lower(p).as_str(), "notesysnote" | "notes")
            }
        }
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [820.0, 760.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        let path = target.path();
        let cancel_arc = cancel.as_arc();
        let res = crate::model::archive::load_notebook_progressive_cancellable(
            path,
            Some(0),
            &cancel_arc,
            |nb, assets, _missing| {
                emit(QuickLookPayload::Notebook {
                    notebook: Arc::new(nb),
                    assets: Arc::new(assets),
                    partial: true,
                });
                true
            },
        )?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        if let Some((nb, assets)) = res {
            emit(QuickLookPayload::Notebook {
                notebook: Arc::new(nb),
                assets: Arc::new(assets),
                partial: false,
            });
        }
        Ok(())
    }
}

// ---- Built-in Viewer 2: Image Viewer (Priority 80) ----------------------------------------------

struct ImageViewer;

impl QuickLookViewer for ImageViewer {
    fn priority(&self) -> i32 {
        80
    }
    fn name(&self) -> &'static str {
        "Image"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        matches!(
            ext_lower(target.path()).as_str(),
            "png" | "jpg" | "jpeg" | "tif" | "tiff"
        )
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [780.0, 620.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        if cancel.is_cancelled() {
            return Ok(());
        }
        let bytes = std::fs::read(target.path()).map_err(|e| e.to_string())?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let orig_w = img.width();
        let orig_h = img.height();
        let bounded = if orig_w > 2048 || orig_h > 2048 {
            img.resize(2048, 2048, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let rgba_img = bounded.to_rgba8();
        let (w, h) = (rgba_img.width() as usize, rgba_img.height() as usize);
        emit(QuickLookPayload::Image {
            width: w,
            height: h,
            rgba: rgba_img.into_raw(),
            info: format!(
                "{orig_w} × {orig_h} px · {}",
                format_bytes(bytes.len() as u64)
            ),
        });
        Ok(())
    }
}

// ---- Built-in Viewer 3: CSV Table Viewer (Priority 70) ------------------------------------------

struct CsvTableViewer;

impl QuickLookViewer for CsvTableViewer {
    fn priority(&self) -> i32 {
        70
    }
    fn name(&self) -> &'static str {
        "CSV Table"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        ext_lower(target.path()) == "csv"
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [840.0, 560.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        let mut rdr = csv::ReaderBuilder::new()
            .flexible(true)
            .from_path(target.path())
            .map_err(|e| e.to_string())?;
        let headers: Vec<String> = rdr
            .headers()
            .map_err(|e| e.to_string())?
            .iter()
            .map(|s| s.to_owned())
            .collect();
        let mut rows = Vec::with_capacity(64);
        let mut total_rows_seen = 0usize;
        let mut truncated = false;
        for rec in rdr.records() {
            if cancel.is_cancelled() {
                return Ok(());
            }
            let r = rec.map_err(|e| e.to_string())?;
            total_rows_seen += 1;
            if rows.len() < 200 {
                rows.push(r.iter().map(|s| s.to_owned()).collect());
            } else {
                truncated = true;
                break;
            }
        }
        emit(QuickLookPayload::CsvTable {
            headers,
            rows,
            total_rows_seen,
            truncated,
        });
        Ok(())
    }
}

// ---- Built-in Viewer 4: ZIP Archive Inspector (Priority 60) -------------------------------------

struct ArchiveZipViewer;

impl QuickLookViewer for ArchiveZipViewer {
    fn priority(&self) -> i32 {
        60
    }
    fn name(&self) -> &'static str {
        "Archive"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        matches!(
            ext_lower(target.path()).as_str(),
            "zip" | "docx" | "odt" | "epub"
        )
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [720.0, 540.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        let file = std::fs::File::open(target.path()).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut entries = Vec::with_capacity(zip.len().min(300));
        let mut total_u = 0u64;
        let mut total_c = 0u64;
        for i in 0..zip.len() {
            if cancel.is_cancelled() {
                return Ok(());
            }
            if let Ok(entry) = zip.by_index(i) {
                total_u = total_u.saturating_add(entry.size());
                total_c = total_c.saturating_add(entry.compressed_size());
                if entries.len() < 300 {
                    entries.push((
                        entry.name().to_owned(),
                        entry.size(),
                        entry.compressed_size(),
                    ));
                }
            }
        }
        emit(QuickLookPayload::ArchiveList {
            entries,
            total_uncompressed: total_u,
            total_compressed: total_c,
        });
        Ok(())
    }
}

// ---- Built-in Viewer 5: Text & Code Viewer (Priority 50) ----------------------------------------

struct TextCodeViewer;

impl QuickLookViewer for TextCodeViewer {
    fn priority(&self) -> i32 {
        50
    }
    fn name(&self) -> &'static str {
        "Text & Code"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        matches!(
            ext_lower(target.path()).as_str(),
            "md" | "markdown"
                | "txt"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "rs"
                | "ts"
                | "js"
                | "py"
                | "html"
                | "css"
                | "xml"
                | "ics"
                | "canvas"
                | "inkside"
                | "log"
        )
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [760.0, 620.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        const MAX_PREVIEW_BYTES: usize = 256 * 1024;
        let mut file = std::fs::File::open(target.path()).map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity(16 * 1024);
        let mut limited = file.by_ref().take((MAX_PREVIEW_BYTES + 1) as u64);
        limited.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        let truncated = buf.len() > MAX_PREVIEW_BYTES;
        if truncated {
            buf.truncate(MAX_PREVIEW_BYTES);
        }
        let text = String::from_utf8_lossy(&buf);
        let lines: Vec<String> = text.lines().take(600).map(|l| l.to_owned()).collect();
        let lang = ext_lower(target.path()).to_ascii_uppercase();
        emit(QuickLookPayload::Text {
            language: if lang.is_empty() {
                "TEXT".to_owned()
            } else {
                lang
            },
            lines,
            truncated: truncated || text.lines().count() > 600,
        });
        Ok(())
    }
}

// ---- Built-in Viewer 5b: Pretty JSON Inspector (Priority 65) ------------------------------------

struct JsonPrettyViewer;

impl QuickLookViewer for JsonPrettyViewer {
    fn priority(&self) -> i32 {
        65
    }
    fn name(&self) -> &'static str {
        "JSON"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        matches!(
            ext_lower(target.path()).as_str(),
            "json" | "canvas" | "inkside"
        )
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [780.0, 620.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        let raw = std::fs::read_to_string(target.path()).map_err(|e| e.to_string())?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        let formatted = serde_json::from_str::<serde_json::Value>(&raw)
            .and_then(|v| serde_json::to_string_pretty(&v))
            .unwrap_or(raw);
        let lines: Vec<String> = formatted.lines().take(600).map(|l| l.to_owned()).collect();
        emit(QuickLookPayload::Text {
            language: "JSON".to_owned(),
            lines,
            truncated: formatted.lines().count() > 600,
        });
        Ok(())
    }
}

// ---- Built-in Viewer 5c: Pure-Rust Hex / Binary Inspector (Priority 20, mirrors BinaryViewer) ---

struct BinaryHexViewer;

impl QuickLookViewer for BinaryHexViewer {
    fn priority(&self) -> i32 {
        20
    }
    fn name(&self) -> &'static str {
        "Hex Dump"
    }
    fn can_handle(&self, target: &QuickLookTarget) -> bool {
        matches!(
            ext_lower(target.path()).as_str(),
            "bin" | "exe" | "dll" | "wasm" | "ttf" | "otf" | "ico" | "pdf" | "dat"
        )
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [760.0, 560.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        const MAX_HEX_BYTES: usize = 4096;
        let mut file = std::fs::File::open(target.path()).map_err(|e| e.to_string())?;
        let total = file.metadata().map(|m| m.len()).unwrap_or(0);
        let mut buf = Vec::with_capacity(MAX_HEX_BYTES);
        file.by_ref()
            .take(MAX_HEX_BYTES as u64)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        let mut lines = Vec::with_capacity(buf.len() / 16 + 1);
        for (row_idx, chunk) in buf.chunks(16).enumerate() {
            let offset = row_idx * 16;
            let mut hex = String::with_capacity(48);
            let mut ascii = String::with_capacity(16);
            for (bi, &b) in chunk.iter().enumerate() {
                if bi == 8 {
                    hex.push(' ');
                }
                hex.push_str(&format!("{b:02X} "));
                ascii.push(if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    '.'
                });
            }
            lines.push(format!("{offset:08X}  {hex:<49} |{ascii}|"));
        }
        emit(QuickLookPayload::Text {
            language: format!("HEX ({})", format_bytes(total)),
            lines,
            truncated: total > MAX_HEX_BYTES as u64,
        });
        Ok(())
    }
}

// ---- Built-in Viewer 6: Generic Metadata Fallback (Priority i32::MIN) ---------------------------

struct GenericMetadataViewer;

impl QuickLookViewer for GenericMetadataViewer {
    fn priority(&self) -> i32 {
        i32::MIN
    }
    fn name(&self) -> &'static str {
        "Info"
    }
    fn can_handle(&self, _target: &QuickLookTarget) -> bool {
        true
    }
    fn prepare(&self, target: &QuickLookTarget, ctx: &mut QuickLookContext) {
        ctx.title = target.display_title();
        ctx.viewer_name = self.name();
        ctx.preferred_size = [520.0, 340.0];
        ctx.is_busy = true;
    }
    fn load(
        &self,
        target: &QuickLookTarget,
        _cancel: &CancelToken,
        emit: &mut dyn FnMut(QuickLookPayload),
    ) -> Result<(), String> {
        let p = target.path();
        let mut rows = vec![("Path".to_owned(), p.display().to_string())];
        let kind = if p.is_dir() {
            let count = std::fs::read_dir(p).map(|rd| rd.count()).unwrap_or(0);
            rows.push(("Items".to_owned(), format!("{count}")));
            "Folder".to_owned()
        } else if let Ok(md) = std::fs::metadata(p) {
            rows.push(("Size".to_owned(), format_bytes(md.len())));
            let ext = ext_lower(p);
            if ext.is_empty() {
                "File".to_owned()
            } else {
                format!(".{ext} File")
            }
        } else {
            "Unavailable".to_owned()
        };
        emit(QuickLookPayload::Metadata { kind, rows });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quicklook_registry_routes_by_priority_and_decodes_text_and_csv() {
        let reg = QuickLookRegistry::builtin();
        let dir = tempfile::tempdir().unwrap();

        let md_path = dir.path().join("notes.md");
        std::fs::write(&md_path, "# Hello\nWorld\n").unwrap();
        let t_md = QuickLookTarget::FilePath(md_path);
        let v_md = reg.find_viewer(&t_md);
        assert_eq!(v_md.name(), "Text & Code");
        let mut got_text = false;
        v_md.load(&t_md, &CancelToken::new(), &mut |payload| {
            if let QuickLookPayload::Text { lines, .. } = payload {
                assert_eq!(lines, vec!["# Hello", "World"]);
                got_text = true;
            }
        })
        .unwrap();
        assert!(got_text);

        let csv_path = dir.path().join("grades.csv");
        std::fs::write(&csv_path, "Subject,Grade\nMath,5.5\nPhysics,6.0\n").unwrap();
        let t_csv = QuickLookTarget::FilePath(csv_path);
        let v_csv = reg.find_viewer(&t_csv);
        assert_eq!(v_csv.name(), "CSV Table");
        let mut got_csv = false;
        v_csv
            .load(&t_csv, &CancelToken::new(), &mut |payload| {
                if let QuickLookPayload::CsvTable { headers, rows, .. } = payload {
                    assert_eq!(headers, vec!["Subject", "Grade"]);
                    assert_eq!(rows.len(), 2);
                    got_csv = true;
                }
            })
            .unwrap();
        assert!(got_csv);
    }
}
