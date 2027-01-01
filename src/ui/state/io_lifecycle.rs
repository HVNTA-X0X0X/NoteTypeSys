//! Persistence, debounced background saving, memory cache trimming, and progressive notebook open.

use super::{AppScreen, LockMode, LockPrompt, NoteSysApp, OpenDocument, SaveStatus};
use crate::model::archive::{NotebookAssets, notebook_archive_path};
use crate::model::document::Notebook;
use std::time::Instant;
use uuid::Uuid;

impl NoteSysApp {
    /// Hand the library index to the background writer (the newest one wins; a failure is reported
    /// on a later frame by `poll_saves`). Call `library_writer.flush()` before anything reads the file.
    pub fn persist_library(&mut self) {
        // Stamp items that just went into the Recycling Bin (their 30 days start now).
        let _ = crate::cloud::trash::reconcile(&mut self.library, chrono::Utc::now());
        self.wide_glyphs_dirty = true;
        self.files.library_changed();
        self.copies.later();
        self.library_writer.write(self.library.clone());
        if self.export_backup.backup_folder.is_some() && self.export_backup.backup_due.is_none() {
            self.export_backup.backup_due =
                Some(Instant::now() + std::time::Duration::from_secs(30));
        }
    }

    /// Release decoded image textures, full-page PDF textures, and quadtrees from inactive tabs
    /// to keep OneNote-grade RAM even with multiple PDFs/notebooks open.
    pub fn evict_inactive_tab_textures(&mut self) {
        if self.open_docs.len() <= 1 {
            return;
        }
        let active = self.active_tab;
        let secondary = if self.split_ui.split_view {
            self.split_ui.split_tab
        } else {
            None
        };
        let mut evicted = false;
        for (i, doc) in self.open_docs.iter_mut().enumerate() {
            if i != active && Some(i) != secondary {
                if !doc.textures.is_empty() || !doc.thumb_images.is_empty() {
                    doc.clear_image_textures();
                    evicted = true;
                }
                if doc.pdf_view.has_full_page_textures() {
                    doc.pdf_view.trim_full_pages();
                    evicted = true;
                }
                if doc.quadtrees.iter().any(|q| q.is_some()) {
                    for slot in &mut doc.quadtrees {
                        *slot = None;
                    }
                    evicted = true;
                }
            }
        }
        if evicted {
            crate::perf::trim_working_set_throttled();
        }
        let budget = crate::perf::HardwareBudget::current();
        if crate::engine::pdf_view::global_pdf_texture_bytes() > budget.pdf_global_cache_max_bytes {
            let per_tab_pressure_cap = (budget.pdf_cache_max_bytes / 2).max(4 * 1024 * 1024);
            for doc in &mut self.open_docs {
                if doc.pdf_view.total_bytes() > per_tab_pressure_cap {
                    doc.pdf_view.trim_to_budget(per_tab_pressure_cap);
                }
            }
        }
    }

    /// Release GPU & spatial caches when leaving the workspace or minimizing the window.
    pub fn trim_memory_caches(&mut self, ctx: &egui::Context, deep_minimized: bool) {
        self.evict_inactive_tab_textures();
        if deep_minimized || self.screen == AppScreen::Library {
            for doc in &mut self.open_docs {
                if !doc.textures.is_empty() || !doc.thumb_images.is_empty() {
                    doc.clear_image_textures();
                }
                if deep_minimized {
                    doc.pdf_view.clear();
                } else {
                    doc.pdf_view.trim_full_pages();
                }
                for slot in &mut doc.quadtrees {
                    *slot = None;
                }
            }
            self.ink_cache.clear();
            crate::engine::ink_chunks::clear();
            crate::engine::smoothing::stroke_cache_clear();
            crate::ui::svg_icons::clear_cache();
            crate::ui::canvas::clear_canvas_caches();
            crate::ui::wordcraft_panels::clear_caches();
            crate::ui::database::clear_view_cache();
            crate::model::document::clear_formula_cache();
            crate::ui::knowledge_standalone::clear_caches();
        }
        if deep_minimized || self.screen != AppScreen::Library {
            self.lib_thumbs.clear();
            self.thumb_pending.clear();
            crate::ui::quicklook_view::close_and_release();
        }
        let flight_open = self.study.flight.is_panel_open() || self.study.flight.is_active();
        crate::ui::flight::clear_atlas_cache_if_closed(ctx, flight_open);
        crate::perf::trim_working_set_throttled();
    }

    /// Start a background save of every open document that has unsaved changes and has waited long
    /// enough. Never while a stroke is being drawn. Costs the UI thread one snapshot per document.
    /// Returns whether something is still waiting to be saved.
    pub fn autosave_tick(&mut self, now: Instant) -> bool {
        self.evict_inactive_tab_textures();
        for d in self.open_docs.iter_mut() {
            d.track_edits(now);
        }
        let writing = self.active_capture.is_some() || self.pen_input.session.in_contact;
        for i in 0..self.open_docs.len() {
            let d = &self.open_docs[i];
            if d.dirty
                && !writing
                && d.unhydrated_pages.is_empty()
                && d.save_due(now)
                && !self.saver.is_busy(d.notebook.id)
            {
                self.begin_background_save(i);
            }
        }
        self.open_docs.iter().any(|d| d.dirty)
    }

    /// Toggle Exam Mode (C012/F321): hides all Answer/Explanation layers and re-conceals study tape
    /// strips on the active notebook for independent recall; exiting restores answers without deleting data.
    pub fn toggle_exam_mode(&mut self) {
        self.study.exam_mode = !self.study.exam_mode;
        let entering = self.study.exam_mode;
        if let Some(doc) = self.active_doc_mut() {
            crate::model::layers::set_answer_layers_visible(&mut doc.notebook, !entering);
            if entering {
                for pg in &mut doc.notebook.pages {
                    for strip in &mut pg.tape_strips {
                        strip.revealed = false;
                    }
                }
            }
            doc.notebook.touch();
        }
        self.notify(if entering {
            crate::i18n::say("Exam Mode ON — Answer layers & study tape concealed")
        } else {
            crate::i18n::say("Exam Mode OFF — Answers restored")
        });
    }

    /// Save the currently open tabs, split-screen reference, and selected study deck as a Subject Workspace (C024).
    pub fn save_subject_workspace(&mut self, name: impl Into<String>) {
        let name = name.into().trim().to_string();
        if name.is_empty() || self.open_docs.is_empty() {
            return;
        }
        let notebook_ids: Vec<Uuid> = self.open_docs.iter().map(|d| d.notebook.id).collect();
        let split_notebook_id = self
            .split_ui
            .split_tab
            .and_then(|i| self.open_docs.get(i))
            .map(|d| d.notebook.id);
        let profile = crate::model::library::SubjectWorkspaceProfile {
            id: Uuid::new_v4(),
            name: name.clone(),
            notebook_ids,
            split_view: self.split_ui.split_view,
            split_notebook_id,
            study_deck_id: self.study.selected_deck_id,
            saved_at: chrono::Utc::now(),
        };
        if let Some(slot) = self
            .library
            .subject_workspaces
            .iter_mut()
            .find(|w| w.name.eq_ignore_ascii_case(&name))
        {
            *slot = profile;
        } else {
            self.library.subject_workspaces.push(profile);
        }
        self.persist_library();
        self.notify(crate::i18n::fill(
            "Saved Subject Study Workspace '{name}'",
            &[&name],
        ));
    }

    /// Restore a saved Subject Study Workspace (tabs, split pane, and linked study deck) (C024).
    pub fn restore_subject_workspace(&mut self, workspace_id: Uuid) {
        let Some(profile) = self
            .library
            .subject_workspaces
            .iter()
            .find(|w| w.id == workspace_id)
            .cloned()
        else {
            return;
        };
        let last_idx = profile.notebook_ids.len().saturating_sub(1);
        for (i, &nb_id) in profile.notebook_ids.iter().enumerate() {
            self.open_notebook_queued(nb_id, None, i == last_idx);
        }
        self.study.selected_deck_id = profile.study_deck_id;
        if profile.split_view
            && let Some(sid) = profile.split_notebook_id
        {
            if let Some(pos) = self.open_docs.iter().position(|d| d.notebook.id == sid) {
                self.split_ui.split_view = true;
                self.split_ui.split_tab = Some(pos);
                self.import_ui.notebook_opener.clear_pending_split();
            } else {
                self.import_ui.notebook_opener.set_pending_split(Some(sid));
            }
        }
        self.notify(crate::i18n::fill(
            "Restored Subject Workspace '{}'",
            &[&profile.name],
        ));
    }

    /// Flush deferred rich-text formatting runs from active `EditorSession`s into their notebooks.
    pub fn flush_text_sessions(&mut self) {
        for doc in &mut self.open_docs {
            if let Some(sess) = self.text_sessions.get_mut(&doc.notebook.id) {
                sess.flush_into_notebook(&mut doc.notebook);
            }
        }
    }

    /// Take a snapshot of the document and queue it for the saver thread. Edits after this call are
    /// not in the snapshot; the document is marked dirty again by them and saved next time.
    pub fn begin_background_save(&mut self, tab_idx: usize) {
        let turn = self
            .open_docs
            .get(tab_idx)
            .map_or(0, |d| crate::model::replaced::turn(d.notebook.id));
        self.take_in_synced(tab_idx);
        if let Some(id) = self.open_docs.get(tab_idx).map(|d| d.notebook.id)
            && let Some(sess) = self.text_sessions.get_mut(&id)
        {
            sess.flush_into_notebook(&mut self.open_docs[tab_idx].notebook);
        }
        let Some(doc) = self.open_docs.get_mut(tab_idx) else {
            return;
        };
        if !doc.unhydrated_pages.is_empty() {
            doc.dirty = true;
            return;
        }
        if let Some(meta) = self
            .library
            .notebooks
            .iter()
            .find(|n| n.id == doc.notebook.id)
        {
            doc.notebook.folder_id = meta.folder_id;
            doc.notebook.workspace.clone_from(&meta.workspace);
            doc.notebook.favorite = meta.favorite;
            doc.notebook.trashed = meta.trashed;
        }
        let id = doc.notebook.id;
        let rev = doc.notebook.revision;
        // The first save already has the right name.
        if !self.library.notebooks.iter().any(|n| n.id == id) {
            let meta = crate::model::archive::build_notebook_meta(&doc.notebook, 0);
            self.library.notebooks.push(meta);
        }
        crate::model::places::name_new(&crate::model::places::root(), &mut self.library, id);
        let job = crate::model::saver::Job {
            id,
            path: notebook_archive_path(id),
            notebook: doc.notebook.clone(),
            assets: doc.assets.files.clone(),
            rev,
            turn,
        };
        doc.dirty = false;
        doc.save_status = SaveStatus::Saving { rev };
        doc.last_saved = Instant::now();
        self.saver.submit(job);
    }

    /// Non-blocking manual save (`Ctrl+S`): enqueues immediately onto the single serialized `Saver`
    /// worker (<1 ms UI latency) with live status feedback and zero competing writes.
    pub fn save_open_doc_async(&mut self, tab_idx: usize) {
        if tab_idx < self.open_docs.len() {
            self.begin_background_save(tab_idx);
        }
    }

    /// Saves because the user asked, and says so once it is really on the disk.
    pub fn save_and_tell(&mut self, tab_idx: usize) {
        self.save_open_doc_async(tab_idx);
        self.tell_saved = self.open_docs.get(tab_idx).map(|d| d.notebook.id);
    }

    /// Apply finished background saves (call every frame; it only takes a lock and drains a list).
    pub fn poll_saves(&mut self) {
        if let Some((id, words)) = &self.find_on_open
            && let Some(doc) = self.open_docs.iter_mut().find(|d| d.notebook.id == *id)
        {
            if let Some(page) = crate::engine::everywhere::page_with(&doc.notebook, words) {
                doc.go_to_page(page);
            }
            self.find_on_open = None;
        }
        for outcome in self.saver.drain() {
            self.save_log.push(outcome.took);
            if self.save_log.len() > 32 {
                self.save_log.remove(0);
            }
            match outcome.result {
                Ok(saved) => {
                    if let Some(d) = self
                        .open_docs
                        .iter_mut()
                        .find(|d| d.notebook.id == outcome.id)
                    {
                        d.saved_rev = d.saved_rev.max(outcome.rev);
                        // Older revisions never clear `dirty` when newer edits landed mid-save,
                        // and `save_status` never stays stuck in `Saving`.
                        if !d.dirty && d.notebook.revision <= outcome.rev {
                            d.dirty = false;
                            d.save_status = SaveStatus::Saved { rev: outcome.rev };
                        } else {
                            d.dirty = true;
                            d.save_status = SaveStatus::Idle;
                        }
                    }
                    self.merge_saved_meta(saved.meta);
                    if self.tell_saved == Some(outcome.id) {
                        self.tell_saved = None;
                        self.notify("Saved");
                    }
                }
                Err(e) if e == crate::model::saver::REPLACED => {
                    // Not written: the next save takes the new file in first.
                    if let Some(d) = self
                        .open_docs
                        .iter_mut()
                        .find(|d| d.notebook.id == outcome.id)
                    {
                        d.dirty = true;
                        d.save_status = SaveStatus::Idle;
                    }
                }
                Err(e) => {
                    if let Some(d) = self
                        .open_docs
                        .iter_mut()
                        .find(|d| d.notebook.id == outcome.id)
                    {
                        d.dirty = true;
                        d.save_status = SaveStatus::Failed {
                            rev: outcome.rev,
                            error: e.clone(),
                        };
                        d.last_saved = Instant::now()
                            .checked_sub(std::time::Duration::from_secs(15))
                            .unwrap_or_else(Instant::now);
                    }
                    self.notify(crate::i18n::fill("Save error: {e}", &[&e]));
                }
            }
        }
        if let Some(e) = self.library_writer.take_error() {
            self.notify(crate::i18n::fill("Failed to save library: {e}", &[&e]));
        }
    }

    /// Wait for queued and running background saves and apply their results.
    pub fn finish_background_saves(&mut self, timeout: std::time::Duration) {
        self.saver.wait_all(timeout);
        self.poll_saves();
    }

    pub(super) fn merge_saved_meta(&mut self, mut meta: crate::model::library::NotebookMeta) {
        if let Some(existing) = self.library.notebooks.iter_mut().find(|n| n.id == meta.id) {
            meta.folder_id = existing.folder_id;
            meta.workspace.clone_from(&existing.workspace);
            meta.favorite = existing.favorite;
            meta.trashed = existing.trashed;
            meta.pos = existing.pos; // keep the card where the user put it
            meta.file = existing.file.take();
            *existing = meta;
        } else {
            self.library.notebooks.push(meta);
        }
        self.persist_library();
    }

    /// Save one document through the single serialized `Saver` worker and wait for durable completion
    /// (closing a tab, exporting, cloud sync, quitting). Never races with a competing caller write.
    pub fn save_open_doc(&mut self, tab_idx: usize) {
        let Some(id) = self.open_docs.get(tab_idx).map(|d| d.notebook.id) else {
            return;
        };
        let mut settled = false;
        for _ in 0..3 {
            let turn = crate::model::replaced::turn(id);
            self.begin_background_save(tab_idx);
            settled = self
                .saver
                .wait_for_doc(id, std::time::Duration::from_secs(60));
            self.poll_saves();
            // Once more if a sync replaced the file in between.
            if crate::model::replaced::turn(id) == turn {
                break;
            }
        }
        if settled && let Some(doc) = self.open_docs.get(tab_idx) {
            let _ = crate::engine::snapshots::capture_snapshot(
                &crate::model::archive::app_data_dir(),
                &doc.notebook,
                &doc.assets,
                "auto-save",
            );
        }
        if !settled {
            if let Some(doc) = self.open_docs.get_mut(tab_idx) {
                doc.dirty = true;
                doc.save_status = SaveStatus::Failed {
                    rev: doc.notebook.revision,
                    error: crate::i18n::say("Save timed out waiting for worker").into(),
                };
            }
            self.notify("Save timed out — edits remain open; click Retry before closing.");
        }
    }

    pub fn finish_recording(&mut self) {
        if let Some((clip_id, wav_bytes, duration_ms)) = self.audio.stop_recording() {
            let asset_name = format!("audio_{clip_id}.wav");
            if let Some(doc) = self
                .open_docs
                .iter_mut()
                .find(|d| Some(d.notebook.id) == self.recording_doc)
            {
                let num = doc.notebook.audio_clips.len() + 1;
                doc.assets.files.insert(asset_name.clone(), wav_bytes);
                doc.notebook
                    .audio_clips
                    .push(crate::model::document::AudioClip {
                        id: clip_id,
                        asset_name,
                        label: crate::i18n::fill("Recording #{num}", &[&num]),
                        duration_ms,
                        created_at: chrono::Utc::now(),
                        bookmarks: Vec::new(),
                    });
                doc.notebook.touch();
                doc.dirty = true;
            }
            self.notify("Recording saved. Tap your ink to hear its moment.");
        }
        self.recording_doc = None;
    }

    pub fn save_all_dirty(&mut self) {
        self.save_all_dirty_ids();
    }

    /// Save every dirty open doc locally and return the saved notebook IDs.
    pub fn save_all_dirty_ids(&mut self) -> Vec<Uuid> {
        self.flush_text_sessions();
        let mut saved_ids = Vec::new();
        let count = self.open_docs.len();
        for i in 0..count {
            let mut changed = self.open_docs[i].dirty;
            if matches!(self.open_docs[i].save_status, SaveStatus::Saving { .. }) {
                let id = self.open_docs[i].notebook.id;
                self.saver
                    .wait_for_doc(id, std::time::Duration::from_secs(60));
                self.poll_saves();
                changed |= self.open_docs[i].dirty;
            }
            if self.open_docs[i].dirty {
                self.save_open_doc(i);
            }
            if changed && !self.open_docs[i].dirty {
                saved_ids.push(self.open_docs[i].notebook.id);
            }
        }
        saved_ids
    }

    /// Save all dirty open documents locally and sync them with the cloud.
    pub fn save_all_dirty_and_push_cloud(&mut self, blocking: bool) {
        let ids = self.save_all_dirty_ids();
        crate::ui::cloud_page::sync_closed_notes(self, &ids, blocking);
    }

    pub fn open_notebook_by_id(&mut self, id: Uuid, jump_to_page: Option<usize>) {
        self.open_notebook_inner(id, jump_to_page, false, true);
    }

    /// Like [`Self::open_notebook_by_id`]. The notebook grows out of `small`, where it was clicked.
    pub fn open_notebook_from(&mut self, ctx: &egui::Context, id: Uuid, small: egui::Rect) {
        crate::ui::zoom::open_when_it_arrives(ctx, small, ctx.content_rect());
        self.open_notebook_by_id(id, None);
        if self.screen != AppScreen::Workspace && !self.import_ui.notebook_opener.is_busy() {
            crate::ui::zoom::cancel();
        }
    }

    pub fn open_notebook_queued(
        &mut self,
        id: Uuid,
        jump_to_page: Option<usize>,
        activate_tab: bool,
    ) {
        self.open_notebook_inner(id, jump_to_page, true, activate_tab);
    }

    pub(super) fn open_notebook_inner(
        &mut self,
        id: Uuid,
        jump_to_page: Option<usize>,
        queued: bool,
        activate_tab: bool,
    ) {
        if let Some(pos) = self.open_docs.iter().position(|d| d.notebook.id == id) {
            if !queued {
                self.import_ui.notebook_opener.cancel();
            }
            if activate_tab {
                self.active_tab = pos;
                self.screen = AppScreen::Workspace;
            }
            if let Some(p) = jump_to_page {
                let max_p = self.open_docs[pos].notebook.pages.len().saturating_sub(1);
                let target = p.min(max_p);
                self.open_docs[pos].go_to_page(target);
                self.import_ui.notebook_opener.remember_page(id, target);
            }
            return;
        }

        let title = self
            .library
            .notebooks
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.title.clone())
            .unwrap_or_else(|| crate::i18n::say("Notebook").into());
        let path = notebook_archive_path(id);

        if crate::ui::notebook_open::NotebookOpener::should_load_async(&path) {
            if queued {
                self.import_ui.notebook_opener.enqueue_batch(
                    id,
                    title,
                    jump_to_page,
                    path,
                    activate_tab,
                );
            } else {
                self.import_ui
                    .notebook_opener
                    .start_async(id, title, jump_to_page, path);
            }
            return;
        }

        match self
            .import_ui
            .notebook_opener
            .load_verified_sync(id, &title)
        {
            Ok((nb, assets)) => {
                self.finish_open_notebook(nb, assets, jump_to_page, Vec::new(), activate_tab)
            }
            Err(e) if e == crate::model::lock::ERR_LOCKED => {
                let target =
                    jump_to_page.or_else(|| self.import_ui.notebook_opener.remembered_page(id));
                self.overlays_ui.lock_prompt =
                    Some(LockPrompt::new(id, LockMode::Unlock { jump: target }));
            }
            Err(e) => {
                self.notify(crate::i18n::fill("Could not open notebook: {e}", &[&e]));
            }
        }
    }

    pub(super) fn finish_open_notebook(
        &mut self,
        nb: Notebook,
        assets: NotebookAssets,
        requested_page: Option<usize>,
        unhydrated_pages: Vec<Uuid>,
        activate_tab: bool,
    ) {
        let id = nb.id;
        if let Some(existing_pos) = self.open_docs.iter().position(|d| d.notebook.id == id) {
            if activate_tab {
                self.active_tab = existing_pos;
                self.screen = AppScreen::Workspace;
            }
            return;
        }
        let target =
            self.import_ui
                .notebook_opener
                .resolve_target_page(id, requested_page, nb.pages.len());
        let mut doc = OpenDocument::new(nb, assets);
        for pid in unhydrated_pages {
            doc.unhydrated_pages.insert(pid);
        }
        doc.go_to_page(target);
        if requested_page
            .is_none_or(|p| self.import_ui.notebook_opener.remembered_page(id) == Some(p))
            && let Some(view) = self.resume.views.get(&id)
        {
            view.give(&mut doc);
        }
        self.import_ui
            .notebook_opener
            .remember_page(id, doc.active_page);
        let _is_large_or_streaming = !doc.unhydrated_pages.is_empty()
            || doc.notebook.pages.len() > 40
            || doc.assets.files.iter().any(|(k, v)| {
                k.to_ascii_lowercase().ends_with(".pdf") && v.len() > 16 * 1024 * 1024
            });
        self.saver.seed(
            doc.notebook.id,
            doc.notebook.clone(),
            doc.assets.files.clone(),
        );
        self.open_docs.push(doc);
        let new_pos = self.open_docs.len() - 1;
        // A sync may have replaced the file while it was being read.
        self.take_in_synced(new_pos);
        if activate_tab || self.open_docs.len() == 1 {
            self.active_tab = new_pos;
            self.screen = AppScreen::Workspace;
        }
        if self.import_ui.notebook_opener.pending_split() == Some(id) {
            self.split_ui.split_view = true;
            self.split_ui.split_tab = Some(new_pos);
            self.import_ui.notebook_opener.clear_pending_split();
        }
        self.cloud.local.touch_recent(id, chrono::Utc::now());
        self.cloud.save_local();
    }

    pub fn poll_notebook_open(&mut self, ctx: &egui::Context) {
        self.import_ui.notebook_opener.set_wake_ctx(ctx);
        if let Some(doc) = self.open_docs.get(self.active_tab) {
            self.import_ui
                .notebook_opener
                .remember_page(doc.notebook.id, doc.active_page);
        }
        for outcome in self.import_ui.notebook_opener.poll() {
            match outcome {
                crate::ui::notebook_open::OpenOutcome::Ready {
                    target_page,
                    notebook,
                    assets,
                    activate_tab,
                    ..
                } => {
                    let id = notebook.id;
                    self.finish_open_notebook(
                        *notebook,
                        assets,
                        target_page,
                        Vec::new(),
                        activate_tab,
                    );
                    if self.overlays_ui.export_after_open == Some(id) {
                        self.overlays_ui.export_after_open = None;
                        if self.active_doc().is_some_and(|d| d.notebook.id == id) {
                            self.overlays_ui.export_sheet = Some(Default::default());
                            self.screen = AppScreen::Library;
                        }
                    }
                }
                crate::ui::notebook_open::OpenOutcome::Locked {
                    id, target_page, ..
                } => {
                    if self.overlays_ui.export_after_open == Some(id) {
                        self.overlays_ui.export_after_open = None;
                    }
                    self.overlays_ui.lock_prompt =
                        Some(LockPrompt::new(id, LockMode::Unlock { jump: target_page }));
                }
                crate::ui::notebook_open::OpenOutcome::Failed {
                    id,
                    title,
                    stage,
                    error,
                    ..
                } => {
                    if self.overlays_ui.export_after_open == Some(id) {
                        self.overlays_ui.export_after_open = None;
                    }
                    self.notify(crate::i18n::fill(
                        "Could not open {title} ([{}]): {error}",
                        &[&title, &stage.as_str(), &error],
                    ));
                }
            }
        }
        let thumb = self
            .import_ui
            .notebook_opener
            .pending_notebook_id()
            .and_then(|pid| self.lib_thumbs.get(&pid).and_then(|(_, t)| t.as_ref()))
            .cloned();
        self.import_ui.notebook_opener.show_hud(ctx, thumb.as_ref());
    }
}
