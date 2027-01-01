//! Document creation, media/clipboard insertion, tab lifecycle, printing, export, and backup/restore.

use super::{
    ActiveTool, AppScreen, BrushChoice, ExportOutcome, ExportRangeMode, InsertPosition, NoteSysApp,
    OpenDocument, parse_page_range,
};
use crate::model::archive::{
    NotebookAssets, build_notebook_meta, load_library_index, load_notes_archive,
    notebook_archive_path, save_notes_archive,
};
use crate::model::document::{CoverStyle, Notebook, Page, PaperTemplate, PaperTheme};
use crate::model::ink::PenTool;
use crate::model::library::Folder;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::path::PathBuf;
use std::time::Instant;
use uuid::Uuid;

/// The picture in the clipboard, as PNG.
pub fn clipboard_png() -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let img = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            img.bytes.as_ref(),
            img.width as u32,
            img.height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(png)
}

impl NoteSysApp {
    pub fn create_and_open_notebook(&mut self, mut nb: Notebook, assets: NotebookAssets) {
        nb.workspace = self.library.active_workspace.clone();
        let path = notebook_archive_path(nb.id);
        let asset_bytes: usize = assets.files.iter().map(|(_, v)| v.len()).sum();
        let _has_large_pdf = assets
            .files
            .iter()
            .any(|(k, v)| k.to_ascii_lowercase().ends_with(".pdf") && v.len() > 16 * 1024 * 1024);
        let async_initial_save =
            cfg!(not(test)) && (nb.is_pdf_document || asset_bytes >= 256 * 1024);
        if async_initial_save {
            let _id = nb.id;
            let _has_pdf = nb.pages.iter().any(|p| p.pdf_page_index.is_some());
            let _page_count = nb.pages.len();
            let mut meta = build_notebook_meta(&nb, asset_bytes as u64);
            meta.workspace = nb.workspace.clone();
            self.library.notebooks.push(meta);
            self.persist_library();
            let mut doc = OpenDocument::new(nb, assets);
            doc.dirty = true;
            self.open_docs.push(doc);
            let tab_idx = self.open_docs.len() - 1;
            self.active_tab = tab_idx;
            self.screen = AppScreen::Workspace;
            self.save_open_doc_async(tab_idx);
            return;
        }
        match save_notes_archive(&path, &nb, &assets) {
            Ok(size) => {
                let meta = build_notebook_meta(&nb, size);
                self.library.notebooks.push(meta);
                self.persist_library();
                self.open_docs.push(OpenDocument::new(nb, assets));
                self.active_tab = self.open_docs.len() - 1;
                self.screen = AppScreen::Workspace;
            }
            Err(e) => {
                self.notify(crate::i18n::fill("Failed to create notebook: {e}", &[&e]));
            }
        }
    }

    pub fn create_quick_scratchpad(&mut self) {
        let nb = Notebook::quick_scratchpad(self.library_ui.current_folder_id);
        self.create_and_open_notebook(nb, NotebookAssets::default());
        self.notify("Created Quick Scratchpad");
    }

    pub fn create_folder(&mut self, name: String) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut f = Folder::new(trimmed, self.library_ui.current_folder_id);
        f.color = self.library_ui.new_folder_color;
        f.workspace = self.library.active_workspace.clone();
        self.library.folders.push(f);
        self.persist_library();
    }

    /// Import a Procreate `.brush` / `.brushset` and select the first brush it contains.
    pub fn import_brush_file(&mut self, path: &std::path::Path) {
        match crate::model::brushes::import_file(path) {
            Ok(rep) if !rep.added.is_empty() => {
                if let Some((id, _)) = rep.added.first() {
                    self.tools.procreate_brush = Some(*id);
                    self.tools.procreate_pen = true;
                    self.tools.active_tool = ActiveTool::Pen;
                    self.tools.pen_profile = PenTool::Pencil;
                }
                let skipped = if rep.skipped.is_empty() {
                    String::new()
                } else {
                    crate::i18n::fill(", {} skipped", &[&rep.skipped.len()])
                };
                self.notify(crate::i18n::fill(
                    "Brushes imported: {}{}",
                    &[&rep.added.len(), &skipped],
                ));
            }
            Ok(_) => self.notify("No brushes found in that file"),
            Err(e) => self.notify(crate::i18n::fill("Brush import failed: {e}", &[&e])),
        }
    }

    /// A file given on the command line or forwarded by a second launch. A `.notes` notebook that
    /// is already in the library is opened as it is; anything else is imported like a dropped file.
    pub fn open_file_argument(&mut self, path: PathBuf) {
        if path.extension().and_then(|s| s.to_str()).is_some_and(|e| {
            e.eq_ignore_ascii_case("notes") || e.eq_ignore_ascii_case("notesysnote")
        }) {
            if let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                && self.library.notebooks.iter().any(|m| m.id == id)
            {
                self.open_notebook_by_id(id, None);
                return;
            }
            if cfg!(not(test))
                && std::fs::metadata(&path)
                    .map(|m| m.len() >= 256 * 1024)
                    .unwrap_or(false)
            {
                self.import_ui.pending_pdf_imports.push_back(path);
                self.notify("Importing notebook in background…");
                return;
            }
            match load_notes_archive(&path) {
                Ok((nb, assets)) => {
                    if self.library.notebooks.iter().any(|m| m.id == nb.id) {
                        self.open_notebook_by_id(nb.id, None);
                    } else {
                        self.create_and_open_notebook(nb, assets);
                        self.notify("Opened notebook");
                    }
                }
                Err(e) => self.notify(crate::i18n::fill(
                    "Could not open {}: {e}",
                    &[&path.display(), &e],
                )),
            }
            return;
        }
        self.import_file_from_path(path);
    }

    fn show_knowledge(&mut self) {
        self.screen = crate::ui::state::AppScreen::Library;
        self.library_ui.section = crate::ui::state::LibrarySection::Knowledge;
    }

    fn show_knowledge_page(
        &mut self,
        ctx: Option<&egui::Context>,
        page: Uuid,
        block: Option<Uuid>,
    ) {
        let note = self.knowledge_space.notes.iter().find(|n| n.id == page);
        match note {
            None => return self.notify("This page does not exist any more"),
            Some(n) if n.trashed => return self.notify("This page is in the Trash"),
            Some(n) => {
                if let Some(b) = block
                    && !n.blocks.iter().any(|x| x.id == b)
                {
                    self.notify("The paragraph is gone. Here is its page");
                }
            }
        }
        self.show_knowledge();
        crate::ui::knowledge_panes::open_page(&mut self.knowledge_space, page);
        if let (Some(c), Some(b)) = (ctx, block) {
            crate::ui::knowledge_panes::scroll_to_block(c, b);
            crate::ui::knowledge_panes::flash_block(c, b);
        }
    }

    /// Handle a `notesys://...` deep link URI or regular file path argument (startup or single-instance).
    pub fn handle_uri_or_path_arg(&mut self, ctx: Option<&egui::Context>, raw: &str) {
        use crate::engine::win_shell::{NoteSysUriTarget, Spot, parse_notesys_uri};
        if let Some(target) = parse_notesys_uri(raw) {
            match target {
                NoteSysUriTarget::OpenNotebook {
                    notebook_id,
                    page_1based,
                    spot,
                } => {
                    self.open_notebook_by_id(notebook_id, None);
                    if let Some(p1) = page_1based
                        && let Some(doc) = self.active_doc_mut()
                    {
                        doc.jump_to_page_with_history(p1.saturating_sub(1));
                        if let Some(Spot::Height(mm)) = spot {
                            doc.show_height(mm);
                        }
                    }
                    if let Some(Spot::Sound { clip, ms }) = spot
                        && let Some(sound) = self.active_doc_mut().and_then(|d| d.sound_of(clip))
                        && let Err(e) = self.audio.play_wav_bytes(clip, &sound, ms)
                    {
                        self.notify(e);
                    }
                }
                NoteSysUriTarget::QuickNote => {
                    self.create_quick_scratchpad();
                }
                NoteSysUriTarget::Scratchpad => {
                    if let Some(c) = ctx {
                        crate::ui::studios::toggle_scratchpad(c);
                    }
                }
                NoteSysUriTarget::GlobalSnip => {
                    if let Some(c) = ctx {
                        crate::ui::studios::open_global_snip_sheet(c);
                    }
                }
                NoteSysUriTarget::KnowledgeNote { title } => {
                    let link = crate::engine::knowledge_inline::LinkIndex::build(
                        &self.knowledge_space.notes,
                    );
                    match link.titles.get(&title.trim().to_lowercase()) {
                        Some(id) => self.show_knowledge_page(ctx, *id, None),
                        None => {
                            self.notify(crate::i18n::fill("There is no page “{title}”", &[&title]))
                        }
                    }
                }
                NoteSysUriTarget::KnowledgePage { page, block } => {
                    self.show_knowledge_page(ctx, page, block);
                }
                NoteSysUriTarget::Today => {
                    if let Some(c) = ctx {
                        self.show_knowledge();
                        let today = chrono::Local::now().date_naive();
                        crate::ui::knowledge_journal::write_today(
                            c,
                            &mut self.knowledge_space,
                            today,
                        );
                    }
                }
                // Any web page can call this, so it only fills in the address.
                NoteSysUriTarget::Clip { url } => crate::ui::web_clip::open(self, Some(&url)),
            }
            return;
        }
        if let Ok(id) = Uuid::parse_str(raw.trim()) {
            self.open_notebook_by_id(id, None);
        } else {
            self.open_file_argument(PathBuf::from(raw));
        }
    }

    /// Open the files or `notesys://` URIs a second launch forwarded and bring this window to the front.
    pub fn poll_instance_requests(&mut self, ctx: &egui::Context) {
        if !self.receives_launch_requests {
            return;
        }
        let now = ctx.input(|i| i.time);
        let key = egui::Id::unique("instance_poll_at");
        let last: f64 = ctx.data(|d| d.get_temp(key)).unwrap_or(0.0);
        if now - last < 0.4 {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(key, now));
        for req in crate::single_instance::take_requests() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            for p in req.paths {
                let s = p.to_string_lossy().into_owned();
                if s == crate::engine::global_hotkey::CAPTURE_ARG {
                    crate::engine::global_hotkey::request_capture();
                    continue;
                }
                self.handle_uri_or_path_arg(Some(ctx), &s);
            }
        }
    }

    pub fn import_file_from_path(&mut self, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        match ext.as_str() {
            "brush" | "brushset" => self.import_brush_file(&path),
            "eml" | "enex" => {
                if let Err(e) = crate::ui::organize::bring_in(self, &path) {
                    self.notify(crate::i18n::fill("Could not read the file: {e}", &[&e]));
                }
            }
            "docx" | "pptx" => {
                match crate::engine::office::import_with_assets(
                    &path,
                    ext == "docx",
                    self.library_ui.current_folder_id,
                ) {
                    Ok((mut nb, assets)) => {
                        nb.workspace = self.library.active_workspace.clone();
                        self.create_and_open_notebook(nb, assets);
                        self.notify("Imported editable Office document");
                    }
                    Err(e) if e == crate::engine::office::LOCKED => {
                        let ask = crate::ui::word_lock::Ask::Open(path, String::new(), None);
                        self.overlays_ui.word_lock = Some(ask);
                    }
                    Err(e) => self.notify(crate::i18n::fill("Office import failed: {e}", &[&e])),
                }
            }
            "odt" | "epub" | "doc" | "xml" => {
                let res = std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| match ext.as_str() {
                        "odt" => crate::engine::wordcraft::import_odt(&b),
                        "epub" => crate::engine::wordcraft_formats::import_epub(&b),
                        "doc" => crate::engine::wordcraft_formats::import_doc_binary(&b),
                        _ => crate::engine::wordcraft_formats::import_wordml2003(
                            &String::from_utf8_lossy(&b),
                        ),
                    });
                match res {
                    Ok((flat, wd)) => {
                        let title = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Imported Document");
                        let mut nb = crate::model::document::Notebook::new_text_document(
                            title,
                            self.library_ui.current_folder_id,
                        );
                        nb.workspace = self.library.active_workspace.clone();
                        nb.flow_text = flat;
                        nb.flow_attrs.clear();
                        nb.word_data = wd;
                        self.create_and_open_notebook(nb, NotebookAssets::default());
                        self.notify(crate::i18n::fill("Imported .{ext} document", &[&ext]));
                    }
                    Err(e) => self.notify(crate::i18n::fill("Import failed: {e}", &[&e])),
                }
            }
            "pdf" => {
                if cfg!(test) {
                    match crate::engine::pdf_io::import_pdf_file(
                        &path,
                        self.library_ui.current_folder_id,
                        self.library.active_workspace.clone(),
                    ) {
                        Ok((nb, assets)) => {
                            let pcount = nb.pages.len();
                            let lcount: usize = nb.pages.iter().map(|p| p.pdf_links.len()).sum();
                            self.create_and_open_notebook(nb, assets);
                            self.notify(crate::i18n::fill(
                                "Imported PDF ({}, {})",
                                &[
                                    &(crate::ui::count_of(pcount, "page")),
                                    &(crate::ui::count_of(lcount, "link")),
                                ],
                            ));
                        }
                        Err(e) => self.notify(e),
                    }
                } else {
                    self.import_ui.pending_pdf_imports.push_back(path);
                    self.notify("Importing PDF in background…");
                }
            }
            "notes" | "notesysnote" => {
                if cfg!(not(test))
                    && std::fs::metadata(&path)
                        .map(|m| m.len() >= 256 * 1024)
                        .unwrap_or(false)
                {
                    self.import_ui.pending_pdf_imports.push_back(path);
                    self.notify("Importing notebook in background…");
                } else {
                    match load_notes_archive(&path) {
                        Ok((mut nb, assets)) => {
                            nb.id = Uuid::new_v4();
                            nb.folder_id = self.library_ui.current_folder_id;
                            self.create_and_open_notebook(nb, assets);
                            self.notify("Imported .notes archive");
                        }
                        Err(e) => self.notify(crate::i18n::fill("Import failed: {e}", &[&e])),
                    }
                }
            }
            "png" | "jpg" | "jpeg" => {
                // A picture opens as a page that is just the picture: no paper around it.
                match crate::engine::formats::import_any_document(
                    &path,
                    self.library_ui.current_folder_id,
                    &self.library.active_workspace,
                ) {
                    Ok((nb, assets)) => {
                        self.create_and_open_notebook(nb, assets);
                        self.notify("Imported image");
                    }
                    Err(e) => self.notify(e),
                }
            }
            "xopp" | "xoj" => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                match crate::engine::xopp::import_xopp_file(&path, &name) {
                    Ok((mut nb, assets, missing)) => {
                        nb.folder_id = self.library_ui.current_folder_id;
                        nb.workspace = self.library.active_workspace.clone();
                        let title = nb.title.clone();
                        self.create_and_open_notebook(nb, assets);
                        self.notify(if missing.is_empty() {
                            crate::i18n::fill("Imported {title}", &[&title])
                        } else {
                            crate::i18n::fill(
                                "Imported {title}, but could not find {}",
                                &[&title, &(missing.join(", "))],
                            )
                        });
                    }
                    Err(e) => self.notify(e),
                }
            }
            _ => {
                match crate::engine::formats::import_any_document(
                    &path,
                    self.library_ui.current_folder_id,
                    &self.library.active_workspace,
                ) {
                    Ok((nb, assets)) => {
                        let title = nb.title.clone();
                        self.create_and_open_notebook(nb, assets);
                        self.notify(crate::i18n::fill("Imported {title}", &[&title]));
                    }
                    Err(e) => self.notify(e),
                }
            }
        }
    }

    pub fn switch_pen_slot(&mut self, slot: usize) {
        let s = slot.min(1);
        let prev = self.active_pen_slot.min(1);
        self.pen_slots[prev] = crate::model::settings::PenSlotPreset {
            tool: self.tools.pen_profile,
            color: self.tools.active_pen_color(),
            width_mm: self.tools.active_pen_width(),
            grade: {
                let BrushChoice::Builtin(g) = self.tools.brush_choice;
                g
            },
        };
        self.active_pen_slot = s;
        let next = self.pen_slots[s].clone();
        self.tools.pen_profile = next.tool;
        self.tools.procreate_pen = false;
        let c_idx = self
            .tools
            .pen_color_idx
            .min(self.tools.pen_colors.len().saturating_sub(1));
        self.tools.pen_colors[c_idx] = next.color;
        let w_idx = self.tools.pen_width_idx.min(2);
        self.tools.pen_widths_mm[w_idx] = next.width_mm;
        if next.tool == crate::model::ink::PenTool::Pencil {
            self.tools.brush_choice = BrushChoice::Builtin(next.grade);
        }
    }

    pub fn apply_dial_actions(&mut self, actions: Vec<crate::engine::dial::DialAction>) {
        use crate::engine::dial::DialAction;
        for act in actions {
            match act {
                DialAction::ModeChanged(m) => self.notify(crate::i18n::fill(
                    "Dial: {}",
                    &[&crate::i18n::say(m.label())],
                )),
                DialAction::AdjustThickness(d) => {
                    let i = self.tools.pen_width_idx.min(2);
                    self.tools.pen_widths_mm[i] = (self.tools.pen_widths_mm[i] + d).clamp(0.2, 8.0);
                }
                DialAction::AdjustOpacity(d) => {
                    self.shape_style.opacity = (self.shape_style.opacity + d).clamp(0.1, 1.0);
                }
                DialAction::AdjustGridSpacing(d) => {
                    self.snap.grid_spacing_mm = (self.snap.grid_spacing_mm + d).clamp(2.0, 25.0);
                    self.snap.show_grid = true;
                }
                DialAction::AdjustZoom(d) => {
                    if let Some(doc) = self.active_doc_mut() {
                        doc.zoom = (doc.zoom + d).clamp(0.35, 3.5);
                    }
                }
                DialAction::Undo => {
                    crate::ui::toolbar_view::perform_undo(self);
                }
                DialAction::Redo => {
                    crate::ui::toolbar_view::perform_redo(self);
                }
            }
        }
    }

    /// Map a screen coordinate (e.g. from drag-and-drop) into `(page_index, x_mm, y_mm)` on the active canvas.
    /// Where everything on a page of the open document is, for [`Self::dust_removed`].
    pub fn page_areas(&self, page: usize) -> Vec<(Uuid, crate::model::ink::Aabb)> {
        self.active_doc()
            .and_then(|d| d.notebook.pages.get(page))
            .map(|p| p.object_areas())
            .unwrap_or_default()
    }

    /// Turn to dust whatever `page` held in `before` and holds no longer.
    pub fn dust_removed(
        &self,
        ctx: &egui::Context,
        page: usize,
        before: &[(Uuid, crate::model::ink::Aabb)],
    ) {
        let Some(&(_, rect)) = self.last_page_rects.iter().find(|(i, _)| *i == page) else {
            return;
        };
        let Some(p) = self.active_doc().and_then(|d| d.notebook.pages.get(page)) else {
            return;
        };
        let left: std::collections::HashSet<Uuid> =
            p.object_areas().into_iter().map(|(id, _)| id).collect();
        let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * self.last_px_per_mm;
        let gone: Vec<egui::Rect> = before
            .iter()
            .filter(|(id, _)| !left.contains(id))
            .map(|(_, b)| {
                egui::Rect::from_min_max(at(b.min_x, b.min_y), at(b.max_x, b.max_y)).expand(3.0)
            })
            .collect();
        let Some(area) = gone.iter().copied().reduce(egui::Rect::union) else {
            return;
        };
        let area = area.expand(2.0).intersect(rect);
        crate::ui::dust::scatter_only(ctx, super::Undo::Edit.key(), area, gone);
    }

    pub fn screen_pos_to_page_mm(&self, pos: egui::Pos2) -> Option<(usize, f32, f32)> {
        let ppm = self.last_px_per_mm;
        if ppm <= 0.0 {
            return None;
        }
        for &(p_idx, rect) in &self.last_page_rects {
            if rect.contains(pos) {
                return Some((
                    p_idx,
                    (pos.x - rect.left()) / ppm,
                    (pos.y - rect.top()) / ppm,
                ));
            }
        }
        None
    }

    /// Insert raw image bytes onto the active page (or a specific dropped page/position) and
    /// immediately select it so rotate / maximize / minimize / scale handles appear right away.
    pub fn insert_image_bytes_into_active_page(
        &mut self,
        bytes: Vec<u8>,
        ext: &str,
        drop_mm: Option<(usize, f32, f32)>,
        stagger_idx: usize,
    ) -> bool {
        if self.open_docs.is_empty() || bytes.is_empty() {
            return false;
        }
        let clean_ext = match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => "jpg",
            "tif" | "tiff" => "tiff",
            _ => "png",
        };
        // Re-encode unsupported/exotic formats (webp/bmp/gif) to PNG if needed; verify image decodes cleanly.
        let decoded = image::load_from_memory(&bytes);
        let (final_bytes, final_ext, aspect) = match decoded {
            Ok(im) => {
                let aspect = im.height().max(1) as f32 / im.width().max(1) as f32;
                if matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "tif" | "tiff"
                ) {
                    (bytes, clean_ext, aspect)
                } else {
                    use image::ImageEncoder;
                    let rgba = im.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let mut png = Vec::new();
                    if image::codecs::png::PngEncoder::new(&mut png)
                        .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
                        .is_ok()
                    {
                        (png, "png", aspect)
                    } else {
                        return false;
                    }
                }
            }
            Err(_) => return false,
        };

        let tab = self.active_tab;
        let Some(doc) = self.open_docs.get_mut(tab) else {
            return false;
        };
        let p_idx = drop_mm
            .map(|(p, _, _)| p)
            .unwrap_or(doc.active_page)
            .min(doc.notebook.pages.len().saturating_sub(1));
        let Some((page_w, page_h)) = doc
            .notebook
            .pages
            .get(p_idx)
            .map(|pg| pg.effective_dimensions_mm())
        else {
            return false;
        };

        // Size cleanly to ~46% of page width, clamped so tall images stay inside the page.
        let mut w_mm = (page_w * 0.46).clamp(48.0, 120.0);
        let mut h_mm = w_mm * aspect;
        let max_h = (page_h * 0.72).max(40.0);
        if h_mm > max_h {
            h_mm = max_h;
            w_mm = (h_mm / aspect.max(0.05)).clamp(20.0, (page_w * 0.88).max(40.0));
        }

        let offset = (stagger_idx as f32) * 6.0;
        let (x, y) = if let Some((_, dx, dy)) = drop_mm {
            (
                (dx - w_mm * 0.5 + offset).clamp(4.0, (page_w - w_mm - 4.0).max(4.0)),
                (dy - h_mm * 0.5 + offset).clamp(4.0, (page_h - h_mm - 4.0).max(4.0)),
            )
        } else {
            (
                ((page_w - w_mm) * 0.5 + offset).clamp(6.0, (page_w - w_mm - 6.0).max(6.0)),
                ((page_h - h_mm) * 0.38 + offset).clamp(6.0, (page_h - h_mm - 6.0).max(6.0)),
            )
        };

        let img_id = Uuid::new_v4();
        let asset_name = format!("img_{img_id}.{final_ext}");
        let layer_id = doc.notebook.active_layer_id;
        doc.push_undo_snapshot(p_idx);
        doc.assets.files.insert(asset_name.clone(), final_bytes);
        if let Some(page) = doc.notebook.pages.get_mut(p_idx) {
            page.images.push(crate::model::ink::PageImage {
                id: img_id,
                asset_name,
                x,
                y,
                width: w_mm,
                height: h_mm,
                rotation_deg: 0.0,
                layer_id,
                ..Default::default()
            });
            // Auto-select the newly inserted/pasted image so rotate, maximize, minimize, and scale handles appear immediately!
            doc.active_text_box_id = None;
            doc.active_sticky_id = None;
            doc.lasso = crate::engine::lasso::LassoSelection {
                page_index: p_idx,
                image_ids: vec![img_id],
                bounds: Some(crate::model::ink::Aabb::from_rect(x, y, w_mm, h_mm)),
                ..Default::default()
            };
            doc.notebook.touch();
            doc.dirty = true;
            return true;
        }
        false
    }

    /// Insert a text snippet (from drag-and-drop `.txt`/`.md` or OS clipboard paste) onto the active canvas page.
    pub fn insert_text_box_into_active_page(
        &mut self,
        text: String,
        drop_mm: Option<(usize, f32, f32)>,
    ) -> bool {
        let trimmed = text.trim();
        if self.open_docs.is_empty() || trimmed.is_empty() {
            return false;
        }
        let tab = self.active_tab;
        let Some(doc) = self.open_docs.get_mut(tab) else {
            return false;
        };
        let p_idx = drop_mm
            .map(|(p, _, _)| p)
            .unwrap_or(doc.active_page)
            .min(doc.notebook.pages.len().saturating_sub(1));
        let Some((page_w, page_h)) = doc
            .notebook
            .pages
            .get(p_idx)
            .map(|pg| pg.effective_dimensions_mm())
        else {
            return false;
        };
        let width = (page_w * 0.55).clamp(64.0, 140.0);
        let height = 28.0_f32;
        let (x, y) = if let Some((_, dx, dy)) = drop_mm {
            (
                (dx - width * 0.5).clamp(8.0, (page_w - width - 8.0).max(8.0)),
                (dy - height * 0.5).clamp(8.0, (page_h - height - 8.0).max(8.0)),
            )
        } else {
            (((page_w - width) * 0.5).max(12.0), 32.0)
        };
        let id = Uuid::new_v4();
        let layer_id = doc.notebook.active_layer_id;
        doc.push_undo_snapshot(p_idx);
        if let Some(page) = doc.notebook.pages.get_mut(p_idx) {
            page.text_boxes.push(crate::model::ink::TextBox {
                id,
                x,
                y,
                width,
                height,
                text: trimmed.to_string(),
                font_size_pt: self.tools.text_font_size,
                color: self.tools.active_pen_color(),
                bold: self.tools.text_bold,
                italic: self.tools.text_italic,
                underline: self.tools.text_underline,
                layer_id,
                ..Default::default()
            });
            doc.lasso = Default::default();
            doc.active_text_box_id = Some(id);
            doc.notebook.touch();
            doc.dirty = true;
            return true;
        }
        false
    }

    /// Paste an image (screenshot/copied picture) or plain text directly from the OS system clipboard
    /// onto the active page. Pasted images are auto-selected with rotate/maximize/minimize/scale handles.
    pub fn paste_system_clipboard_into_active_page(&mut self) -> bool {
        let Ok(mut cb) = arboard::Clipboard::new() else {
            return false;
        };
        if let Some(png) = clipboard_png()
            && self.insert_image_bytes_into_active_page(png, "png", None, 0)
        {
            self.notify("Picture pasted. Drag its handles to size or turn it.");
            return true;
        }
        if let Ok(txt) = cb.get_text()
            && !txt.trim().is_empty()
            && self.insert_text_box_into_active_page(txt, None)
        {
            self.notify("Pasted text box onto page");
            return true;
        }
        false
    }

    pub fn insert_image_into_active_page(&mut self) {
        if self.open_docs.is_empty() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                crate::i18n::say("Images"),
                &["png", "jpg", "jpeg", "tiff", "tif"],
            )
            .pick_file()
        else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            self.notify("Failed to read image file");
            return;
        };
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("png")
            .to_lowercase();
        if self.insert_image_bytes_into_active_page(bytes, &ext, None, 0) {
            self.notify("Image inserted — drag handles to scale, rotate, maximize, or minimize");
        } else {
            self.notify("Unsupported or corrupted image file");
        }
    }

    /// Insert the pages of a PDF or `.notes` file into the open notebook.
    pub fn import_pages_from_path(&mut self, path: PathBuf, at: InsertPosition) {
        if self.open_docs.is_empty() {
            return;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let loaded = if ext == "pdf" {
            crate::engine::pdf_io::import_pdf_file(
                &path,
                None,
                self.library.active_workspace.clone(),
            )
        } else if matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "gif"
        ) {
            crate::engine::formats::import_any_document(&path, None, &self.library.active_workspace)
        } else {
            load_notes_archive(&path)
        };
        match loaded {
            Ok((mut src_nb, src_assets)) => {
                let count = src_nb.pages.len();
                if let Some(doc) = self.open_docs.get_mut(self.active_tab) {
                    let insert_at = match at {
                        InsertPosition::Before => doc.active_page,
                        InsertPosition::After => {
                            (doc.active_page + 1).min(doc.notebook.pages.len())
                        }
                        InsertPosition::LastPage => doc.notebook.pages.len(),
                    };
                    doc.notebook
                        .remap_destinations(|n| Some(if n >= insert_at { n + count } else { n }));
                    src_nb.remap_destinations(|n| (n < count).then_some(n + insert_at));
                    let prefix = Uuid::new_v4();
                    let rename = |key: &str| format!("{prefix}_{key}");
                    let mut clips = HashMap::default();
                    let mut caption_names = HashMap::default();
                    for mut clip in src_nb.audio_clips {
                        let id = Uuid::new_v4();
                        clips.insert(clip.id, id);
                        caption_names.insert(
                            crate::engine::transcript::asset_name(clip.id),
                            crate::engine::transcript::asset_name(id),
                        );
                        clip.id = id;
                        clip.asset_name = rename(&clip.asset_name);
                        doc.notebook.audio_clips.push(clip);
                    }
                    doc.notebook.outline.extend(src_nb.outline);
                    for (i, mut p) in src_nb.pages.into_iter().enumerate() {
                        if p.pdf_page_index.is_some() {
                            p.pdf_asset =
                                Some(rename(p.pdf_asset.as_deref().unwrap_or("source.pdf")));
                        }
                        p.background_asset = p.background_asset.as_deref().map(rename);
                        for image in &mut p.images {
                            image.asset_name = rename(&image.asset_name);
                        }
                        for stroke in &mut p.strokes {
                            stroke.audio_clip_id =
                                stroke.audio_clip_id.and_then(|id| clips.get(&id).copied());
                        }
                        p.id = Uuid::new_v4();
                        doc.notebook.pages.insert(insert_at + i, p);
                        doc.quadtrees.insert(insert_at + i, None);
                    }
                    for (k, v) in src_assets.files {
                        let target = caption_names.remove(&k).unwrap_or_else(|| rename(&k));
                        doc.assets.files.insert(target, v);
                    }
                    doc.notebook.touch();
                    doc.dirty = true;
                    // Show what was just added (a picture page, a few PDF pages), not the page we left.
                    doc.go_to_page(insert_at);
                }
                let page_word = if count == 1 {
                    crate::i18n::say("page")
                } else {
                    crate::i18n::say("pages")
                };
                self.notify(crate::i18n::fill(
                    "Imported {count} {page_word} into notebook",
                    &[&count, &page_word],
                ));
            }
            Err(e) => self.notify(crate::i18n::fill("Import pages failed: {e}", &[&e])),
        }
    }

    pub fn copy_active_page(&mut self) {
        let Some(doc) = self.active_doc() else { return };
        let index = doc.active_page;
        let mut page = doc.notebook.pages[index].clone();
        for link in std::sync::Arc::make_mut(&mut page.pdf_links) {
            link.target_page_index = link
                .target_page_index
                .filter(|&target| target == index)
                .map(|_| 0);
        }
        let mut copy = Notebook::new(
            crate::i18n::say("Copied page"),
            None,
            CoverStyle::NoCover,
            page.paper_size(),
            page.template,
            page.theme,
        );
        let mut keys: HashSet<String> = page
            .images
            .iter()
            .map(|image| image.asset_name.clone())
            .collect();
        keys.extend(page.background_asset.clone());
        if page.pdf_page_index.is_some() {
            keys.insert(
                page.pdf_asset
                    .clone()
                    .unwrap_or_else(|| "source.pdf".into()),
            );
        }
        for clip in &doc.notebook.audio_clips {
            if page
                .strokes
                .iter()
                .any(|stroke| stroke.audio_clip_id == Some(clip.id))
            {
                keys.insert(clip.asset_name.clone());
                keys.insert(crate::engine::transcript::asset_name(clip.id));
                copy.audio_clips.push(clip.clone());
            }
        }
        copy.pages = vec![page];
        let assets = NotebookAssets {
            files: doc
                .assets
                .files
                .iter()
                .filter(|(k, _)| keys.contains(*k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        };
        let result = (|| {
            let file = tempfile::Builder::new()
                .prefix(crate::starting::COPIED)
                .suffix(".notes")
                .tempfile()
                .map_err(|e| e.to_string())?;
            save_notes_archive(file.path(), &copy, &assets)?;
            Ok::<_, String>(file)
        })();
        match result {
            Ok(file) => {
                self.copied_page = Some(file);
                self.notify("Page copied. Use Add Page to paste it.");
            }
            Err(e) => self.notify(crate::i18n::fill("Could not copy page: {e}", &[&e])),
        }
    }

    /// Add a picture as a page of its own (works in notebooks and in marked-up PDFs alike).
    pub fn insert_image_page(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Images",
                &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif"],
            )
            .pick_file()
        else {
            return;
        };
        let pos = self.drawer_tools.add_page_position;
        self.import_pages_from_path(path, pos);
    }

    pub fn insert_blank_page(
        &mut self,
        pos: InsertPosition,
        template: PaperTemplate,
        theme: PaperTheme,
    ) {
        let Some(doc) = self.open_docs.get_mut(self.active_tab) else {
            return;
        };
        let (w, h) = doc
            .notebook
            .pages
            .get(doc.active_page)
            .map(|p| (p.width_mm, p.height_mm))
            .unwrap_or_else(|| doc.notebook.default_size.dimensions_mm());
        let mut page = Page::new(doc.notebook.default_size, template, theme);
        page.width_mm = w;
        page.height_mm = h;

        let idx = match pos {
            InsertPosition::Before => doc.active_page,
            InsertPosition::After => (doc.active_page + 1).min(doc.notebook.pages.len()),
            InsertPosition::LastPage => doc.notebook.pages.len(),
        };
        doc.notebook
            .remap_destinations(|n| Some(if n >= idx { n + 1 } else { n }));
        doc.notebook.pages.insert(idx, page);
        doc.quadtrees.insert(idx, None);
        doc.go_to_page(idx);
        doc.notebook.touch();
        doc.dirty = true;
    }

    pub fn active_doc(&self) -> Option<&OpenDocument> {
        self.open_docs.get(self.active_tab)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut OpenDocument> {
        self.open_docs.get_mut(self.active_tab)
    }

    /// Opens the tab again that was closed last.
    pub fn reopen_tab(&mut self) {
        while let Some((id, page)) = self.closed_tabs.pop() {
            let there = self
                .library
                .notebooks
                .iter()
                .any(|n| n.id == id && !n.trashed);
            if there && self.open_docs.iter().all(|d| d.notebook.id != id) {
                self.open_notebook_by_id(id, Some(page));
                return;
            }
        }
        self.notify("No tab was closed");
    }

    /// Pins a tab to the left, or lets it go.
    pub fn pin_tab(&mut self, idx: usize) {
        let Some(id) = self.open_docs.get(idx).map(|d| d.notebook.id) else {
            return;
        };
        if self.library.pinned_tabs.contains(&id) {
            self.library.pinned_tabs.retain(|p| *p != id);
        } else {
            self.library.pinned_tabs.push(id);
        }
        self.sort_tabs();
        self.persist_library();
    }

    /// Puts the pinned tabs first. What is shown stays shown.
    pub fn sort_tabs(&mut self) {
        let pins = &self.library.pinned_tabs;
        let place = |d: &OpenDocument| {
            let id = d.notebook.id;
            pins.iter().position(|p| *p == id).unwrap_or(usize::MAX)
        };
        if self.open_docs.is_sorted_by_key(place) {
            return;
        }
        let id_at = |app: &Self, i: usize| app.open_docs.get(i).map(|d| d.notebook.id);
        let shown = id_at(self, self.active_tab);
        let split = self.split_ui.split_tab.and_then(|i| id_at(self, i));
        let out = self.split_ui.popout_tab.and_then(|i| id_at(self, i));
        self.open_docs.sort_by_key(place);
        let at = |id: Option<Uuid>| {
            let id = id?;
            self.open_docs.iter().position(|d| d.notebook.id == id)
        };
        let (shown, split, out) = (at(shown), at(split), at(out));
        self.active_tab = shown.unwrap_or(0);
        self.split_ui.split_tab = split;
        self.split_ui.popout_tab = out;
    }

    /// Closes a tab as soon as this frame is over. The last one shrinks back into its card.
    pub fn close_tab_softly(&mut self, idx: usize) {
        self.closing_tab = self.open_docs.get(idx).map(|d| d.notebook.id);
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx >= self.open_docs.len() {
            return;
        }
        if self.recording_doc == Some(self.open_docs[idx].notebook.id) {
            self.finish_recording();
        }
        // A save of this document may be running: let it land (and report a failure) before closing.
        let closing = self.open_docs[idx].notebook.id;
        if let Some(mut sess) = self.text_sessions.remove(&closing) {
            let before_rev = self.open_docs[idx].notebook.revision;
            sess.flush_into_notebook(&mut self.open_docs[idx].notebook);
            if self.open_docs[idx].notebook.revision != before_rev {
                self.open_docs[idx].dirty = true;
            }
        }
        let was_dirty = self.open_docs[idx].dirty;
        // It may also still wait behind the save of another notebook.
        let landed = self
            .saver
            .wait_for_doc(closing, std::time::Duration::from_secs(60));
        self.poll_saves();
        if !landed {
            self.notify("Save timed out — edits remain open; click Retry before closing.");
            return;
        }
        if self.open_docs[idx].dirty {
            self.save_open_doc(idx);
            if self.open_docs[idx].dirty {
                return;
            }
        }
        crate::engine::asyncload::Loader::global().cancel_doc(closing);
        let closed_pages: Vec<Uuid> = self.open_docs[idx]
            .notebook
            .pages
            .iter()
            .map(|p| p.id)
            .collect();
        self.closed_tabs.retain(|t| t.0 != closing);
        self.closed_tabs
            .push((closing, self.open_docs[idx].active_page));
        if self.closed_tabs.len() > 30 {
            self.closed_tabs.remove(0);
        }
        self.open_docs.remove(idx);
        self.ink_cache.evict_pages(&closed_pages);
        crate::engine::ink_chunks::evict_pages(&closed_pages);
        self.saver.forget(closing);
        crate::perf::trim_working_set_throttled();
        if was_dirty {
            crate::ui::cloud_page::sync_closed_notes(self, &[closing], false);
        }
        self.active_capture = None;
        if self.open_docs.is_empty() {
            self.ink_cache.clear();
            crate::engine::ink_chunks::clear();
            self.screen = AppScreen::Library;
            self.split_ui.presentation_mode = false;
            self.zoom_window.open = false;
            self.split_ui.split_view = false;
            self.split_ui.split_focus_secondary = false;
            self.split_ui.split_tab = None;
            self.split_ui.popout_tab = None;
            self.active_tab = 0;
        } else {
            if idx < self.active_tab {
                self.active_tab -= 1;
            }
            self.active_tab = self.active_tab.min(self.open_docs.len() - 1);
            self.split_ui.split_tab = self
                .split_ui
                .split_tab
                .and_then(|i| (i != idx).then(|| i - usize::from(i > idx)));
            self.split_ui.popout_tab = self
                .split_ui
                .popout_tab
                .and_then(|i| (i != idx).then(|| i - usize::from(i > idx)));
            if self.split_ui.split_tab.is_none() {
                self.split_ui.split_view = false;
                self.split_ui.split_focus_secondary = false;
            }
        }
    }

    pub fn export_active_vector_pdf(&mut self) {
        self.export_rendered_pages(false, Default::default());
    }

    pub fn export_rendered_pages(
        &mut self,
        png: bool,
        layers: crate::engine::pdf_io::ExportLayers,
    ) {
        let Some(doc) = self.open_docs.get(self.active_tab) else {
            return;
        };
        let total = doc.notebook.pages.len();
        let indices: Vec<usize> = match self.drawer_tools.export_range_mode {
            ExportRangeMode::AllPages => (0..total).collect(),
            ExportRangeMode::CurrentPage => vec![doc.active_page.min(total.saturating_sub(1))],
            ExportRangeMode::CustomRange => {
                parse_page_range(&self.drawer_tools.export_range_text, total)
            }
        };
        if indices.is_empty() {
            self.notify("No valid pages in range");
            return;
        }
        let (label, ext) = match (png, indices.len()) {
            (true, 1) => (crate::i18n::say("PNG image"), "png"),
            (true, _) => (crate::i18n::say("PNG images in ZIP"), "zip"),
            _ => (crate::i18n::say("Vector PDF"), "pdf"),
        };
        let base = doc.notebook.title.replace(['/', '\\', ':'], "_");
        let notebook = doc.notebook.clone();
        let assets = doc.assets.clone();
        if self.export_busy() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{base}.{ext}"))
            .add_filter(label, &[ext])
            .save_file()
        else {
            return;
        };
        self.spawn_export(
            &crate::i18n::fill("Exporting {label}…", &[&label]),
            move || {
                let result = (|| -> Result<(), String> {
                    use std::io::Write as _;
                    let dir = path
                        .parent()
                        .ok_or(crate::i18n::say("Invalid output folder"))?;
                    let mut tmp =
                        tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
                    if png {
                        let render = |i| {
                            crate::engine::pdf_io::render_page_png(
                                &notebook, &assets, i, 1800, layers,
                            )
                        };
                        if indices.len() == 1 {
                            tmp.write_all(&render(indices[0])?)
                                .map_err(|e| e.to_string())?;
                        } else {
                            let mut archive = zip::ZipWriter::new(
                                std::io::BufWriter::with_capacity(64 * 1024, tmp.as_file_mut()),
                            );
                            for &i in &indices {
                                archive
                                    .start_file(
                                        format!("page-{:04}.png", i + 1),
                                        zip::write::SimpleFileOptions::default()
                                            .compression_method(zip::CompressionMethod::Stored),
                                    )
                                    .map_err(|e| e.to_string())?;
                                archive.write_all(&render(i)?).map_err(|e| e.to_string())?;
                            }
                            let mut bw = archive.finish().map_err(|e| e.to_string())?;
                            bw.flush().map_err(|e| e.to_string())?;
                        }
                    } else {
                        crate::engine::pdf_io::export_pdf_layers(
                            tmp.path(),
                            &notebook,
                            &assets,
                            &indices,
                            layers,
                        )?;
                    }
                    tmp.persist(path).map_err(|e| e.to_string())?;
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        let n = indices.len();
                        let page_word = if n == 1 {
                            crate::i18n::say("page")
                        } else {
                            crate::i18n::say("pages")
                        };
                        Ok((
                            crate::i18n::fill(
                                "Exported {n} {page_word} as {label}",
                                &[&n, &page_word, &label],
                            ),
                            None,
                        ))
                    }
                    Err(e) => Err(crate::i18n::fill("Export failed: {e}", &[&e])),
                }
            },
        );
    }

    /// Export pages as SVG (the same page-selection rules as PDF export). One page -> save file;
    /// several -> pick a folder and write `<title>_p<N>.svg` for each.
    pub fn export_active_svg(&mut self) {
        let Some(doc) = self.open_docs.get(self.active_tab) else {
            return;
        };
        let total = doc.notebook.pages.len();
        let indices: Vec<usize> = match self.drawer_tools.export_range_mode {
            ExportRangeMode::AllPages => (0..total).collect(),
            ExportRangeMode::CurrentPage => vec![doc.active_page.min(total.saturating_sub(1))],
            ExportRangeMode::CustomRange => {
                parse_page_range(&self.drawer_tools.export_range_text, total)
            }
        };
        if indices.is_empty() {
            self.notify("No valid pages in range");
            return;
        }
        let base = doc.notebook.title.replace(['/', '\\', ':'], "_");
        let write = |path: std::path::PathBuf, page: usize| {
            crate::engine::svg_io::notebook_page_to_svg(&doc.notebook, &doc.assets, page)
                .and_then(|svg| std::fs::write(path, svg).map_err(|e| e.to_string()))
        };
        if indices.len() == 1 {
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{base}.svg"))
                .add_filter("SVG", &["svg"])
                .save_file()
            else {
                return;
            };
            match write(path, indices[0]) {
                Ok(()) => self.notify("Exported SVG"),
                Err(e) => self.notify(crate::i18n::fill("SVG export failed: {e}", &[&e])),
            }
        } else {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else {
                return;
            };
            let mut ok = 0;
            for &i in &indices {
                if write(dir.join(format!("{base}_p{}.svg", i + 1)), i).is_ok() {
                    ok += 1;
                }
            }
            let page_word = if ok == 1 {
                crate::i18n::say("page")
            } else {
                crate::i18n::say("pages")
            };
            self.notify(crate::i18n::fill(
                "Exported {ok} SVG {page_word}",
                &[&ok, &page_word],
            ));
        }
    }

    /// Everything in the open notebook as files that other programs can open.
    pub fn export_plain_files(&mut self) {
        let Some(doc) = self.active_doc() else {
            self.notify("Open a document first");
            return;
        };
        let name = format!("{}.md", doc.notebook.title.replace(['/', '\\', ':'], "_"));
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name(&name)
            .add_filter(crate::i18n::say("Markdown"), &["md"])
            .save_file()
        else {
            return;
        };
        let Some(doc) = self.active_doc() else {
            return;
        };
        let pages: Vec<usize> = (0..doc.notebook.pages.len()).collect();
        let done = crate::engine::plain_copy::write(&dest, &doc.notebook, &doc.assets, &pages);
        self.notify(match done {
            Ok(files) => crate::i18n::fill(
                "Saved {} at {}",
                &[&(crate::ui::count_of(files.len(), "file")), &dest.display()],
            ),
            Err(e) => crate::i18n::fill("Could not save the files: {e}", &[&e]),
        });
    }

    pub fn export_active_xopp(&mut self) {
        let Some(doc) = self.active_doc() else {
            self.notify("Open a document first");
            return;
        };
        let default_name = format!("{}.xopp", doc.notebook.title.replace(['/', '\\', ':'], "_"));
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter(crate::i18n::say("Xournal++ document"), &["xopp"])
            .save_file()
        else {
            return;
        };
        let Some(doc) = self.active_doc() else {
            return;
        };
        match crate::engine::xopp::export_xopp_file(&doc.notebook, &doc.assets, &dest) {
            Ok(left_out) if left_out.is_empty() => {
                self.notify(crate::i18n::fill("Exported {}", &[&dest.display()]));
            }
            Ok(left_out) => self.notify(crate::i18n::fill(
                "Exported {} without {}",
                &[&dest.display(), &(left_out.join(", "))],
            )),
            Err(e) => self.notify(crate::i18n::fill("Xournal++ export failed: {e}", &[&e])),
        }
    }

    /// Export the pages on a worker thread and hand the PDF to the print handler; a long notebook
    /// used to freeze the window for seconds while it was rendered on the UI thread.
    pub fn print_pages(&mut self, all: bool) {
        if self.export_busy() {
            return;
        }
        let Some(doc) = self.active_doc() else { return };
        if doc.notebook.pages.is_empty() {
            return;
        }
        let pages: Vec<usize> = if all {
            (0..doc.notebook.pages.len()).collect()
        } else {
            vec![doc.active_page.min(doc.notebook.pages.len() - 1)]
        };
        let notebook = doc.notebook.clone();
        let assets = doc.assets.clone();
        self.spawn_export(
            crate::i18n::say("Preparing pages for printing…"),
            move || {
                let fail = |e: String| crate::i18n::fill("Printing failed: {e}", &[&e]);
                let pdf = tempfile::Builder::new()
                    .prefix(crate::starting::PRINTED)
                    .suffix(".pdf")
                    .tempfile()
                    .map_err(|e| fail(e.to_string()))?;
                crate::engine::pdf_io::export_notebook_to_pdf(
                    pdf.path(),
                    &notebook,
                    &assets,
                    &pages,
                )
                .map_err(fail)?;
                notesys_print::print_pdf(pdf.path()).map_err(fail)?;
                Ok((
                    crate::i18n::say("Sent PDF to the print handler").to_owned(),
                    Some(pdf),
                ))
            },
        );
    }

    /// Prepare a subset/ordered PDF using `plan` and send it to `printer` (or the default handler).
    pub fn print_with_plan(
        &mut self,
        plan: crate::engine::pdf_print::PrintPlan,
        printer: Option<String>,
        pdf_override: Option<Vec<u8>>,
    ) {
        if self.export_busy() {
            return;
        }
        let base = if let Some(bytes) = pdf_override {
            Ok(bytes)
        } else if let Some(doc) = self.active_doc() {
            let pages: Vec<usize> = (0..doc.notebook.pages.len()).collect();
            let nb = doc.notebook.clone();
            let assets = doc.assets.clone();
            // Defer notebook export to the worker thread so large PDFs never block the UI.
            self.spawn_export(
                crate::i18n::say("Preparing pages for printing…"),
                move || {
                    let fail = |e: String| crate::i18n::fill("Printing failed: {e}", &[&e]);
                    let raw = crate::engine::pdf_io::export_pdf_layers_to_bytes(
                        &nb,
                        &assets,
                        &pages,
                        crate::engine::pdf_io::ExportLayers::default(),
                    )
                    .map_err(fail)?;
                    let (prepared, count) =
                        crate::engine::pdf_print::subset_pdf_for_print(&raw, &plan)
                            .map_err(fail)?;
                    let pdf = tempfile::Builder::new()
                        .prefix(crate::starting::PRINTED)
                        .suffix(".pdf")
                        .tempfile()
                        .map_err(|e| fail(e.to_string()))?;
                    std::fs::write(pdf.path(), &prepared).map_err(|e| fail(e.to_string()))?;
                    notesys_print::print_pdf_to(pdf.path(), printer.as_deref()).map_err(fail)?;
                    Ok((
                        crate::i18n::fill("Sent {} page(s) to the printer", &[&count]),
                        Some(pdf),
                    ))
                },
            );
            return;
        } else {
            Err("No active document".to_owned())
        };
        if let Ok(bytes) = base {
            self.spawn_export(
                crate::i18n::say("Preparing pages for printing…"),
                move || {
                    let fail = |e: String| crate::i18n::fill("Printing failed: {e}", &[&e]);
                    let (prepared, count) =
                        crate::engine::pdf_print::subset_pdf_for_print(&bytes, &plan)
                            .map_err(fail)?;
                    let pdf = tempfile::Builder::new()
                        .prefix(crate::starting::PRINTED)
                        .suffix(".pdf")
                        .tempfile()
                        .map_err(|e| fail(e.to_string()))?;
                    std::fs::write(pdf.path(), &prepared).map_err(|e| fail(e.to_string()))?;
                    notesys_print::print_pdf_to(pdf.path(), printer.as_deref()).map_err(fail)?;
                    Ok((
                        crate::i18n::fill("Sent {} page(s) to the printer", &[&count]),
                        Some(pdf),
                    ))
                },
            );
        }
    }

    /// True (and tells the user) while an export or print job is still running.
    pub(super) fn export_busy(&mut self) -> bool {
        if self.export_backup.export_worker.is_some() {
            self.notify("Another export is still running");
            return true;
        }
        false
    }

    /// Run a slow export on a worker thread; `job` returns the toast text (or an error toast).
    pub(super) fn spawn_export(
        &mut self,
        busy: &str,
        job: impl FnOnce() -> ExportOutcome + Send + 'static,
    ) {
        match std::thread::Builder::new()
            .name("notesys-export".into())
            .spawn(job)
        {
            Ok(handle) => {
                self.export_backup.export_worker = Some(handle);
                self.notify(busy.to_owned());
            }
            Err(error) => self.notify(crate::i18n::fill("Export failed: {error}", &[&error])),
        }
    }

    pub fn poll_exports(&mut self) {
        if self
            .export_backup
            .export_worker
            .as_ref()
            .is_some_and(|job| job.is_finished())
            && let Some(job) = self.export_backup.export_worker.take()
        {
            match job.join().unwrap_or_else(|_| {
                Err(crate::i18n::say("Export failed: the worker stopped unexpectedly").into())
            }) {
                Ok((message, keep)) => {
                    if let Some(file) = keep {
                        self.export_backup.print_files.push(file);
                    }
                    self.notify(message);
                }
                Err(message) => self.notify(message),
            }
        } else if self.export_backup.export_worker.is_some() {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::ClockOrSpinner);
        }
    }

    pub fn set_backup_folder(&mut self, folder: Option<PathBuf>) {
        self.export_backup.backup_folder = folder;
        self.export_backup.backup_due = self
            .export_backup
            .backup_folder
            .as_ref()
            .map(|_| Instant::now());
    }

    pub fn tick_backup(&mut self, ctx: &egui::Context) {
        use std::time::Duration;
        if self
            .export_backup
            .backup_worker
            .as_ref()
            .is_some_and(|job| job.is_finished())
            && let Some(job) = self.export_backup.backup_worker.take()
        {
            let result = job
                .join()
                .unwrap_or_else(|_| Err(crate::i18n::say("Backup worker stopped").into()));
            if let Err(message) = result {
                self.notify(crate::i18n::fill(
                    "Automatic backup failed: {message}",
                    &[&message],
                ));
                self.export_backup.backup_due = self
                    .export_backup
                    .backup_folder
                    .as_ref()
                    .map(|_| Instant::now() + Duration::from_secs(300));
            }
        }
        if self.export_backup.backup_worker.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        let (Some(folder), Some(due)) = (
            &self.export_backup.backup_folder,
            self.export_backup.backup_due,
        ) else {
            return;
        };
        if due > Instant::now() {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            return;
        }
        let path = folder.join(format!(
            "NoteTypeSys-{}.zip",
            chrono::Local::now().format("%Y-%m-%d")
        ));
        self.export_backup.backup_due = None;
        self.library_writer.flush();
        self.export_backup.backup_worker = Some(std::thread::spawn(move || {
            crate::model::backup::backup_library(&path).map(|_| ())
        }));
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    pub fn backup_library_dialog(&mut self) {
        self.save_all_dirty();
        self.persist_library();
        self.library_writer.flush();
        let stamp = chrono::Local::now().format("%Y-%m-%d").to_string();
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("NoteTypeSys-backup-{stamp}.zip"))
            .add_filter(crate::i18n::say("NoteTypeSys backup"), &["zip"])
            .save_file()
        else {
            return;
        };
        match crate::model::backup::backup_library(&path) {
            Ok(s) => self.notify(crate::i18n::fill(
                "Backed up {} files ({} MB)",
                &[
                    &s.files,
                    &format_args!("{:.1}", s.bytes as f64 / 1_048_576.0),
                ],
            )),
            Err(e) => self.notify(crate::i18n::fill("Backup failed: {e}", &[&e])),
        }
    }

    /// Everything that came out of a backup next to the notebooks is read again.
    fn after_restore(&mut self) {
        use crate::engine::knowledge_standalone::KnowledgeSpace;
        self.knowledge_space = KnowledgeSpace::load_or_default();
        self.school = Default::default();
        self.task_store = crate::model::tasks::TaskStore::load();
        self.signature_library = crate::model::signatures::SignatureLibrary::load();
        self.custom_tpl = super::CustomTemplateState::load();
        super::super::files::follow_now(self);
    }

    pub fn restore_library_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(crate::i18n::say("NoteTypeSys backup"), &["zip"])
            .pick_file()
        else {
            return;
        };
        // Validate & preview backup contents safely before overwriting user files (C003).
        match crate::model::backup::preview_backup(&path) {
            Ok(prev) => {
                self.save_all_dirty();
                let _ = self.saver.wait_all(std::time::Duration::from_secs(30));
                self.poll_saves();
                self.library_writer.flush();
                self.knowledge_space.flush_if_dirty_sync();
                let _ = self.school.save_now();
                match crate::model::backup::restore_library(&path) {
                    Ok(s) => {
                        self.open_docs.clear();
                        self.library = load_library_index();
                        self.after_restore();
                        self.screen = AppScreen::Library;
                        self.notify(crate::i18n::fill(
                            "Verified & restored {} notebook(s) ({} files, {} MB) from backup",
                            &[
                                &prev.notebook_count,
                                &s.files,
                                &format_args!("{:.1}", prev.total_bytes as f64 / 1_048_576.0),
                            ],
                        ));
                    }
                    Err(e) => self.notify(crate::i18n::fill("Restore failed: {e}", &[&e])),
                }
            }
            Err(e) => self.notify(crate::i18n::fill("Backup validation failed: {e}", &[&e])),
        }
    }

    pub fn export_image_format(
        &mut self,
        fmt: crate::engine::formats::ImageExportFormat,
        layers: crate::engine::pdf_io::ExportLayers,
    ) {
        let Some(doc) = self.open_docs.get(self.active_tab) else {
            return;
        };
        let total = doc.notebook.pages.len();
        let indices: Vec<usize> = match self.drawer_tools.export_range_mode {
            ExportRangeMode::AllPages => (0..total).collect(),
            ExportRangeMode::CurrentPage => vec![doc.active_page.min(total.saturating_sub(1))],
            ExportRangeMode::CustomRange => {
                parse_page_range(&self.drawer_tools.export_range_text, total)
            }
        };
        if indices.is_empty() {
            self.notify("No valid pages in range");
            return;
        }
        let base = doc.notebook.title.replace(['/', '\\', ':'], "_");
        let notebook = doc.notebook.clone();
        let assets = doc.assets.clone();
        if self.export_busy() {
            return;
        }
        let busy = crate::i18n::fill("Exporting {}…", &[&crate::i18n::say(fmt.label())]);
        if indices.len() == 1 {
            let ext = fmt.ext();
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{base}.{ext}"))
                .add_filter(crate::i18n::say(fmt.label()), &[ext])
                .save_file()
            else {
                return;
            };
            self.spawn_export(&busy, move || {
                crate::engine::pdf_io::render_page_png(&notebook, &assets, indices[0], 1800, layers)
                    .and_then(|png| image::load_from_memory(&png).map_err(|e| e.to_string()))
                    .and_then(|dyn_img| crate::engine::formats::encode_image_bytes(&dyn_img, fmt))
                    .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()))
                    .map(|()| {
                        (
                            crate::i18n::fill("Exported {}", &[&crate::i18n::say(fmt.label())]),
                            None,
                        )
                    })
                    .map_err(|e| crate::i18n::fill("Export failed: {e}", &[&e]))
            });
        } else {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else {
                return;
            };
            self.spawn_export(&busy, move || {
                crate::engine::formats::export_pages_as_images(
                    &notebook, &assets, &indices, 1800, fmt, layers, &dir,
                )
                .map(|paths| {
                    (
                        crate::i18n::fill(
                            "Exported {} {} files",
                            &[&paths.len(), &crate::i18n::say(fmt.label())],
                        ),
                        None,
                    )
                })
                .map_err(|e| crate::i18n::fill("Export failed: {e}", &[&e]))
            });
        }
    }

    pub fn export_text_reviews_file(&mut self, markdown: bool) {
        let Some(doc) = self.open_docs.get(self.active_tab) else {
            return;
        };
        let ext = if markdown { "md" } else { "txt" };
        let base = doc.notebook.title.replace(['/', '\\', ':'], "_");
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{base}_reviews.{ext}"))
            .add_filter(crate::i18n::say("Text Reviews"), &[ext])
            .save_file()
        else {
            return;
        };
        let content = crate::engine::formats::export_text_reviews(&doc.notebook, markdown);
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            if let Err(e) = std::fs::write(&path, content) {
                log_warn!(
                    "export",
                    "Text reviews export failed for {}: {e}",
                    path.display()
                );
            } else {
                log_info!("export", "Exported text reviews to {}", path.display());
            }
        });
        self.notify("Exporting text reviews\u{2026}");
    }

    pub fn export_active_notes_archive(&mut self) {
        if self.export_busy() {
            return;
        }
        self.save_open_doc(self.active_tab);
        let Some(doc) = self.open_docs.get(self.active_tab) else {
            return;
        };
        let default_name = format!(
            "{}.notesysnote",
            doc.notebook.title.replace(['/', '\\', ':'], "_")
        );
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter(
                crate::i18n::say("NoteTypeSys note"),
                &["notesysnote", "notes"],
            )
            .save_file()
        else {
            return;
        };
        let id = doc.notebook.id;
        let nb = doc.notebook.clone();
        let assets = doc.assets.clone();
        if !self.library.shared_copies.contains(&id) {
            self.library.shared_copies.push(id);
            self.persist_library();
        }
        self.spawn_export(
            crate::i18n::say("Saving shareable notebook copy\u{2026}"),
            move || {
                save_notes_archive(&path, &nb, &assets)
                    .map(|_| {
                        (
                            crate::i18n::say("Saved shareable notebook copy").to_owned(),
                            None,
                        )
                    })
                    .map_err(|e| crate::i18n::fill("Export failed: {e}", &[&e]))
            },
        );
    }
}
