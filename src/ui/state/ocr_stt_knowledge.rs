//! Local OCR, dictation (STT), translation, Knowledge index sync, trash expiry, and auto-lock.

use super::{AppScreen, NoteSysApp, OpenDocument};
use crate::model::archive::{build_notebook_meta, load_notes_archive, notebook_archive_path};
use std::sync::mpsc;
use std::time::Instant;
use uuid::Uuid;

impl NoteSysApp {
    /// Read the printed text on a page (pictures, scans, PDF pages) in the background via Apex OCR
    /// and keep it as searchable text. Nothing leaves this computer.
    pub fn start_ocr(&mut self, page_index: usize) {
        self.start_ocr_mode(self.active_tab, page_index, false);
    }

    pub(super) fn start_ocr_mode(&mut self, tab_index: usize, page_index: usize, silent: bool) {
        if self.ocr_ui.coordinator.is_busy() {
            if silent {
                return;
            }
            self.ocr_ui.coordinator.cancel();
        }
        let Some(doc) = self.open_docs.get(tab_index) else {
            return;
        };
        let Some(page) = doc.notebook.pages.get(page_index) else {
            return;
        };
        let (nb_id, page_id, width_mm, height_mm) =
            (doc.notebook.id, page.id, page.width_mm, page.height_mm);
        let mut single_page = page.clone();
        single_page.template = crate::model::document::PaperTemplate::Blank;
        single_page.theme = crate::model::document::PaperTheme::White;
        let mut needed_files = crate::model::archive::AssetMap::default();
        if let Some(ref k) = single_page.pdf_asset
            && let Some(bytes) = doc.assets.files.get_arc(k)
        {
            needed_files.insert_arc(k.clone(), bytes.clone());
        }
        for img in &single_page.images {
            if let Some(bytes) = doc.assets.files.get_arc(&img.asset_name) {
                needed_files.insert_arc(img.asset_name.clone(), bytes.clone());
            }
        }
        single_page.template = crate::model::document::PaperTemplate::Blank;
        let mut nb = crate::model::document::Notebook::new(
            doc.notebook.title.clone(),
            doc.notebook.folder_id,
            doc.notebook.cover,
            crate::model::document::PaperSize::A4,
            crate::model::document::PaperTemplate::Blank,
            crate::model::document::PaperTheme::White,
        );
        nb.id = nb_id;
        nb.pages = vec![single_page];
        let assets = crate::model::archive::NotebookAssets {
            files: needed_files,
        };
        let language = self.tools.recognition_language.clone();
        let req = crate::ocr::OcrRequest {
            notebook_id: nb_id,
            page_id,
            page_size_mm: (width_mm, height_mm),
            language,
            budget: self.ocr_ui.budget,
            timeout: crate::ocr::DEFAULT_OCR_TIMEOUT,
            prefer_fast_native: silent,
            input: crate::ocr::OcrInput::RenderNotebookPage {
                notebook: Box::new(nb),
                assets,
                page_index: 0,
                render_width_px: if silent { 1280 } else { 1800 },
            },
        };
        if let Err(e) = self.ocr_ui.coordinator.submit(req) {
            if !silent {
                self.notify(format!("Could not start OCR: {e}"));
            }
        } else if !silent {
            self.notify("Reading the text on this page\u{2026}");
        }
    }

    /// Explicitly queue all pages of the active notebook for manual OCR when requested by the user.
    pub fn start_manual_ocr_all_pages(&mut self) {
        let Some(doc) = self.open_docs.get(self.active_tab) else {
            return;
        };
        let nb_id = doc.notebook.id;
        let total = doc.notebook.pages.len();
        if total == 0 {
            return;
        }
        self.ocr_ui.manual_queue.clear();
        for idx in 0..total {
            self.ocr_ui.manual_queue.push_back((nb_id, idx));
        }
        if let Some((id, first_page)) = self.ocr_ui.manual_queue.pop_front()
            && let Some(tab) = self.open_docs.iter().position(|d| d.notebook.id == id)
        {
            self.start_ocr_mode(tab, first_page, false);
            self.notify(format!("Running OCR on {total} pages\u{2026}"));
        }
    }

    /// Cancel any active or queued manual OCR jobs.
    pub fn cancel_manual_ocr(&mut self) {
        self.ocr_ui.manual_queue.clear();
        self.ocr_ui.coordinator.cancel();
        self.notify("OCR cancelled");
    }

    /// Open the Translate sheet, optionally pre-populating text and triggering translation.
    pub fn open_translate(&mut self, initial_text: Option<String>) {
        self.translate_ui.open = true;
        if self.translate_ui.from == crate::engine::translate::Lang::Auto {
            let guessed = crate::engine::translate::Lang::from_recognition_name(
                &self.tools.recognition_language,
            );
            if guessed != crate::engine::translate::Lang::Auto && guessed != self.translate_ui.to {
                self.translate_ui.from = guessed;
            }
        }
        if let Some(txt) = initial_text {
            let trimmed = txt.trim().to_string();
            if !trimmed.is_empty() {
                self.translate_ui.source = trimmed.clone();
                self.translate_ui.error = None;
                let _ = self.translate_ui.service.submit(
                    trimmed,
                    self.translate_ui.from,
                    self.translate_ui.to,
                );
            }
        } else if self.translate_ui.source.is_empty()
            && !self.text_select.selected_text.trim().is_empty()
        {
            let trimmed = self.text_select.selected_text.trim().to_string();
            self.translate_ui.source = trimmed.clone();
            self.translate_ui.error = None;
            let _ = self.translate_ui.service.submit(
                trimmed,
                self.translate_ui.from,
                self.translate_ui.to,
            );
        }
    }

    pub fn poll_translate(&mut self) {
        let Some(outcome) = self.translate_ui.service.poll() else {
            return;
        };
        self.translate_ui.detected_from = outcome.detected_from;
        match outcome.result {
            Ok(txt) => {
                self.translate_ui.output = txt;
                self.translate_ui.error = None;
                if outcome.offline_fallback {
                    self.notify("Translated via offline phrase glossary");
                }
            }
            Err(e) => {
                self.translate_ui.error = Some(e);
            }
        }
    }

    pub fn cancel_ocr(&mut self) {
        if self.ocr_ui.coordinator.is_busy() {
            self.ocr_ui.coordinator.cancel();
            self.notify("Cancelled text recognition");
        }
    }

    /// Toggle Speech-to-Text voice dictation (Handy-adapted pure-Rust pipeline).
    pub fn toggle_dictation(&mut self) {
        if self.stt.is_active() {
            self.stt.stop();
            self.notify("Stopping dictation\u{2026}");
            return;
        }
        // Avoid mic contention with audio-synced recording.
        if self.audio.is_recording() {
            self.finish_recording();
        }
        self.stt_partial.clear();
        let lang = self
            .tools
            .recognition_language
            .split(['-', '_'])
            .next()
            .unwrap_or("en")
            .to_ascii_lowercase();
        let cfg = crate::engine::stt::SttConfig {
            language: lang,
            custom_words: crate::engine::stt::dictation_custom_words(),
            remove_fillers: crate::engine::stt::dictation_remove_fillers(),
            ..Default::default()
        };
        if let Err(e) = self.stt.start(cfg) {
            self.notify(format!("Dictation unavailable: {e}"));
        }
    }

    /// Drain finalized and partial transcripts from the background STT engine.
    pub fn poll_stt(&mut self) {
        use crate::engine::stt::SttEvent;
        for ev in self.stt.poll_events() {
            match ev {
                SttEvent::Partial(text) => {
                    self.stt_partial = text;
                }
                SttEvent::Final(tr) => {
                    self.stt_partial.clear();
                    crate::engine::stt::record_dictation_history(&tr.text);
                    self.insert_dictated_text(&tr.text);
                }
                SttEvent::Error(e) => {
                    self.stt_partial.clear();
                    self.notify(format!("Dictation: {e}"));
                }
                SttEvent::Stopped => {
                    self.stt_partial.clear();
                }
            }
        }
    }

    pub(super) fn insert_dictated_text(&mut self, phrase: &str) {
        let trimmed = phrase.trim();
        if trimmed.is_empty() {
            return;
        }
        let tab_idx = self.active_tab;
        let Some(doc) = self.open_docs.get_mut(tab_idx) else {
            return;
        };
        if doc.notebook.kind == crate::model::document::DocumentKind::TextDocument {
            let doc_id = doc.notebook.id;
            if let Some(sess) = self.text_sessions.get_mut(&doc_id) {
                sess.insert_dictated(&mut doc.notebook, trimmed);
            } else {
                let mut append = String::new();
                if let Some(last) = doc.notebook.flow_text.chars().next_back()
                    && !last.is_whitespace()
                    && !trimmed.starts_with([',', '.', '!', '?', ';', ':'])
                {
                    append.push(' ');
                }
                append.push_str(trimmed);
                doc.notebook.flow_text.push_str(&append);
                doc.notebook.flow_attrs = crate::engine::richtext::encode_runs(&vec![
                        crate::engine::richtext::CharStyle::default();
                        crate::engine::richtext::char_len(&doc.notebook.flow_text)
                    ]);
            }
            doc.notebook.touch();
            doc.dirty = true;
            return;
        }

        let p_idx = doc.active_page;
        let active_tb_id = doc.active_text_box_id;
        doc.push_undo_snapshot(p_idx);
        let Some(page) = self.open_docs[tab_idx].notebook.pages.get_mut(p_idx) else {
            return;
        };
        if let Some(tb_id) = active_tb_id
            && let Some(tb) = page.text_boxes.iter_mut().find(|t| t.id == tb_id)
        {
            if let Some(last) = tb.text.chars().next_back()
                && !last.is_whitespace()
                && !trimmed.starts_with([',', '.', '!', '?', ';', ':'])
            {
                tb.text.push(' ');
            }
            tb.text.push_str(trimmed);
        } else {
            let y_next = page
                .text_boxes
                .iter()
                .map(|t| t.y + t.height + 6.0)
                .fold(28.0f32, f32::max)
                .min((page.height_mm - 28.0).max(28.0));
            let tb = crate::model::ink::TextBox {
                id: Uuid::new_v4(),
                x: 24.0,
                y: y_next,
                width: (page.width_mm - 48.0).max(60.0),
                height: 16.0,
                text: trimmed.to_string(),
                font_size_pt: 12.0,
                color: crate::model::ink::RgbaColor::rgb(28, 28, 30),
                ..Default::default()
            };
            let new_id = tb.id;
            page.text_boxes.push(tb);
            self.open_docs[tab_idx].active_text_box_id = Some(new_id);
        }
        self.open_docs[tab_idx].notebook.touch();
        self.open_docs[tab_idx].dirty = true;
    }

    /// Take finished OCR or model download results (call every frame).
    pub fn poll_ocr(&mut self) {
        if let Some(rx) = &self.ocr_ui.download_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.ocr_ui.download_rx = None;
                    match res {
                        Ok(msg) => self.notify(msg),
                        Err(e) => self.notify(format!("OCR model download failed: {e}")),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ocr_ui.download_rx = None;
                }
            }
        }

        let Some(outcome) = self.ocr_ui.coordinator.poll() else {
            return;
        };
        let has_more_batch = !self.ocr_ui.manual_queue.is_empty();
        match outcome.result {
            Ok(out) => {
                let n = out.spans.len();
                if std::env::var_os("NOTESYS_OCR_IMAGE").is_some() {
                    eprintln!(
                        "OCR ({}, {:.1} ms): {n} lines; first: {:?}; last: {:?}",
                        out.backend,
                        out.total_ms,
                        out.spans.first().map(|s| &s.text),
                        out.spans.last().map(|s| &s.text)
                    );
                }
                if !out.markdown.trim().is_empty() {
                    self.ocr_ui.last_markdown =
                        Some((outcome.notebook_id, outcome.page_id, out.markdown));
                }
                if let Some(doc) = self
                    .open_docs
                    .iter_mut()
                    .find(|d| d.notebook.id == outcome.notebook_id)
                    && let Some(p) = doc
                        .notebook
                        .pages
                        .iter_mut()
                        .find(|p| p.id == outcome.page_id)
                {
                    let filtered: Vec<_> = out
                        .spans
                        .into_iter()
                        .filter(|sp| {
                            if !crate::ocr::is_plausible_ocr_line(&sp.text, sp.confidence) {
                                return false;
                            }
                            let cx = (sp.bounds.min_x + sp.bounds.max_x) * 0.5;
                            let cy = (sp.bounds.min_y + sp.bounds.max_y) * 0.5;
                            let covered_by_native = p.pdf_text_spans.iter().any(|nat| {
                                let h = if nat.height_mm > 0.0 {
                                    nat.height_mm
                                } else {
                                    (nat.font_size_pt * 0.38).max(2.5)
                                };
                                let w = if nat.width_mm > 0.0 {
                                    nat.width_mm
                                } else {
                                    (nat.text.len() as f32 * nat.font_size_pt * 0.22).max(3.0)
                                };
                                cx >= nat.x_mm - 1.5
                                    && cx <= nat.x_mm + w + 1.5
                                    && cy >= nat.y_mm - 1.5
                                    && cy <= nat.y_mm + h + 1.5
                            });
                            !covered_by_native
                        })
                        .collect();
                    p.ocr_spans = filtered;
                    doc.notebook.touch();
                    doc.dirty = true;
                    if doc.doc_search_open {
                        doc.refresh_search();
                    }
                }
                if !has_more_batch {
                    self.notify(if n == 0 {
                        "No printed text was found on this page".to_string()
                    } else if n == 1 {
                        "Found 1 line of text; the page is now searchable".to_string()
                    } else {
                        format!("Found {n} lines of text; the page is now searchable")
                    });
                } else if let Some((nb_id, p_idx)) = self.ocr_ui.manual_queue.pop_front()
                    && let Some(tab_idx) =
                        self.open_docs.iter().position(|d| d.notebook.id == nb_id)
                {
                    self.start_ocr_mode(tab_idx, p_idx, true);
                }
            }
            Err(crate::ocr::OcrServiceError::Cancelled) => {
                self.ocr_ui.manual_queue.clear();
            }
            Err(e) => {
                self.ocr_ui.manual_queue.clear();
                self.notify(format!("Text recognition failed: {e}"));
            }
        }
    }

    /// A notebook's file was replaced by a sync: show the new content in its open tab (if it has
    /// unsaved edits they are kept and saved over it, as the file on disk has been merged already).
    pub fn reload_open_notebook(&mut self, id: Uuid) {
        let Some(pos) = self.open_docs.iter().position(|d| d.notebook.id == id) else {
            return;
        };
        if self.open_docs[pos].dirty {
            self.notify("This notebook changed in the cloud while you were editing; your edits are kept and will be saved on top");
            return;
        }
        if let Ok((nb, assets)) = load_notes_archive(&notebook_archive_path(id)) {
            let page = self.open_docs[pos]
                .active_page
                .min(nb.pages.len().saturating_sub(1));
            let mut doc = OpenDocument::new(nb, assets);
            doc.go_to_page(page);
            self.open_docs[pos] = doc;
        }
    }

    /// Delete what has been in the Recycling Bin for 30 days. Cheap; called now and then.
    pub fn purge_expired_trash(&mut self) {
        self.library_ui.trash_checked = Some(Instant::now());
        let expired = crate::cloud::trash::reconcile(&mut self.library, chrono::Utc::now());
        if expired.notebooks.is_empty() && expired.folders.is_empty() {
            self.persist_library();
            return;
        }
        for id in &expired.notebooks {
            let archive = notebook_archive_path(*id);
            let _ = crate::model::recovery::clear(&archive);
            let _ = std::fs::remove_file(archive);
            self.cloud.trash_remote(*id);
            self.cloud.local.forget_notebook(*id);
        }
        self.library
            .notebooks
            .retain(|n| !expired.notebooks.contains(&n.id));
        self.library
            .folders
            .retain(|f| !expired.folders.contains(&f.id));
        let split_nb_id = self
            .split_ui
            .split_tab
            .and_then(|i| self.open_docs.get(i).map(|d| d.notebook.id));
        self.open_docs
            .retain(|d| !expired.notebooks.contains(&d.notebook.id));
        self.active_tab = self.active_tab.min(self.open_docs.len().saturating_sub(1));
        self.split_ui.split_tab =
            split_nb_id.and_then(|id| self.open_docs.iter().position(|d| d.notebook.id == id));
        self.cloud.save_local();
        self.persist_library();
        let gone = expired.notebooks.len() + expired.folders.len();
        let item_word = if gone == 1 { "item" } else { "items" };
        self.notify(format!(
            "{gone} {item_word} deleted after 30 days in the Recycling Bin"
        ));
    }

    /// Re-lock notebooks that have been idle past the Document Privacy timeout and close their
    /// tabs. Called every frame; cheap.
    pub fn tick_auto_lock(&mut self, had_user_input: bool) {
        // Activity in a protected, open notebook keeps it unlocked (no per-frame disk I/O).
        if had_user_input
            && let Some(doc) = self.open_docs.get(self.active_tab)
            && doc.is_protected
        {
            self.auto_lock
                .touch(&notebook_archive_path(doc.notebook.id));
        }
        if self.auto_lock.is_empty() {
            return;
        }
        let minutes = self.master.privacy().auto_lock_minutes;
        // A notebook that is open but not frontmost is still counted as idle.
        for path in self.auto_lock.expire(minutes) {
            let before = self.open_docs.len();
            self.open_docs
                .retain(|d| notebook_archive_path(d.notebook.id) != path);
            if self.open_docs.len() != before {
                self.active_tab = self.active_tab.min(self.open_docs.len().saturating_sub(1));
                if self.open_docs.is_empty() {
                    self.screen = AppScreen::Library;
                }
            }
        }
    }

    /// Every notebook file in the library (for re-encrypting on a password change).
    pub fn all_notebook_paths(&self) -> Vec<std::path::PathBuf> {
        self.library
            .notebooks
            .iter()
            .map(|m| notebook_archive_path(m.id))
            .collect()
    }

    /// After a lock, unlock, or password change: bring the library entry in line with the file.
    /// A locked notebook leaves no searchable text in the plaintext library index and no cached
    /// thumbnail; an unlocked one gets both back.
    pub fn refresh_lock_meta(&mut self, id: Uuid) {
        let path = notebook_archive_path(id);
        let protected = crate::model::lock::is_protected(&path);
        for doc in &mut self.open_docs {
            if doc.notebook.id == id {
                doc.is_protected = protected;
            }
        }
        self.lib_thumbs.remove(&id);
        let rebuilt = if protected {
            None
        } else {
            load_notes_archive(&path).ok().map(|(nb, _)| {
                build_notebook_meta(&nb, std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0))
            })
        };
        if let Some(m) = self.library.notebooks.iter_mut().find(|m| m.id == id) {
            m.locked = protected;
            match rebuilt {
                Some(fresh) => m.search_corpus = fresh.search_corpus,
                None => m.search_corpus.clear(),
            }
            m.file_size_bytes = std::fs::metadata(&path)
                .map(|x| x.len())
                .unwrap_or(m.file_size_bytes);
        }
        self.persist_library();
    }
}
