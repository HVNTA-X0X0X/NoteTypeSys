//! Per-tab open document state, image/PDF texture caches, and page navigation.

use super::types::SaveStatus;
use super::{SAVE_LONGEST, SAVE_QUIET, SAVE_RETRY};
use crate::engine::lasso::LassoSelection;
use crate::engine::spatial::StrokeQuadtree;
use crate::engine::undo::UndoStack;
use crate::model::archive::{NotebookAssets, notebook_archive_path};
use crate::model::document::Notebook;
use egui::TextureHandle;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::time::Instant;
use uuid::Uuid;

pub struct OpenDocument {
    pub notebook: Notebook,
    pub assets: NotebookAssets,
    pub undo: UndoStack,
    pub pdf_view: crate::engine::pdf_view::PdfView,
    pub redaction: crate::ui::redaction::Redaction,
    pub active_page: usize,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub dirty: bool,
    pub last_saved: Instant,
    pub saved_rev: u64,
    pub save_status: SaveStatus,
    /// Debounce bookkeeping: a cheap fingerprint of the content, when it last changed, and when the
    /// document first became unsaved.
    pub edit_fp: u64,
    pub edit_changed: Instant,
    pub dirty_since: Option<Instant>,
    pub quadtrees: Vec<Option<StrokeQuadtree>>,
    pub lasso: LassoSelection,
    pub lasso_polygon: Vec<(f32, f32)>,
    /// Alignment guides shown while a selection is dragged, and the un-snapped drag in progress.
    pub lasso_guides: Vec<crate::model::boxes::Guide>,
    pub lasso_drag: Option<(crate::model::ink::Aabb, (f32, f32))>,
    pub active_text_box_id: Option<Uuid>,
    pub active_sticky_id: Option<Uuid>,
    pub textures: HashMap<String, TextureHandle>,
    /// The egui pass in which each entry of `textures` was last drawn. Entries drawn in this pass
    /// or the one before are on screen and never evicted; the rest go least recently drawn first.
    pub texture_used: HashMap<String, u64>,
    /// Images being decoded in the background, and since when.
    pub pending_images: HashMap<String, Instant>,
    /// Images that could not be decoded, and when. They are not retried for a while: a broken
    /// file would otherwise be decoded again on every frame.
    pub failed_images: HashMap<String, Instant>,
    /// Small decodes of page backgrounds for the sidebar thumbnails, with the pass last drawn in.
    pub thumb_images: HashMap<String, (TextureHandle, u64)>,
    pub pending_thumb_images: HashMap<String, Instant>,
    pub doc_search_open: bool,
    pub doc_search_query: String,
    pub doc_search_case: bool,
    pub doc_search_word: bool,
    pub doc_search_regex: bool,
    pub doc_search_hits: Vec<crate::engine::search::SearchHit>,
    pub doc_search_idx: usize,
    pub doc_search_last: (String, bool, bool, bool, u64),
    pub doc_search_err: Option<String>,
    /// Cached fuzzy search panel results `(page_index, score, snippet)` keyed by `(query, revision)`.
    pub doc_panel_search_key: (String, u64),
    pub doc_panel_search_hits: Vec<(usize, i32, String)>,
    /// Cached markups table rows keyed by `notebook.revision`.
    pub markups_cache_rev: u64,
    pub markups_cache_rows: Vec<crate::engine::markup_io::MarkupRow>,
    /// Cached on open and refreshed on lock/unlock so `tick_auto_lock` never probes disk per frame.
    pub is_protected: bool,
    /// When `Some(y_mm)`, renders the interactive draggable Insert/Remove Vertical Space divider (C005).
    pub insert_space_divider_y: Option<f32>,
    /// When true, selecting a single stroke shows draggable centerline control-point handles (C006).
    pub stroke_node_edit: bool,
    /// Page IDs still waiting for background hydration after an editable-first open.
    pub unhydrated_pages: HashSet<Uuid>,
    /// Pages explicitly modified while background hydration is in progress.
    pub locally_edited_pages: HashSet<Uuid>,
    /// Bumped on non-dirty layout updates (e.g. progressive hydration) to refresh virtualized layout.
    pub layout_version: u64,
    /// Cached O(log N) vertical page layout for large notebooks & PDFs.
    pub virtual_layout: crate::ui::canvas::viewport::VirtualPageLayout,
    /// Reading-position back/forward history `(page_idx, pan_x, pan_y, zoom)` for `Alt + Left` / `Alt + Right`.
    pub nav_back_stack: Vec<(usize, f32, f32, f32)>,
    pub nav_forward_stack: Vec<(usize, f32, f32, f32)>,
    /// The zoom at which the whole page or spread was last fitted into the view, zero to fit it
    /// next time. It follows the window until the reader zooms.
    pub fit: Option<f32>,
    /// The page that is being turned, where one spread is shown at a time.
    pub flip: Option<crate::ui::canvas::flip::Flip>,
}

impl OpenDocument {
    pub fn refresh_search_debounced(&mut self, ctx: &egui::Context, immediate: bool) {
        let deb_id = egui::Id::unique(("doc_search_debouncer", self.notebook.id));
        let query_snapshot = self.doc_search_query.clone();
        let (settled, wait) = ctx.data_mut(|d| {
            let deb = d.get_temp_mut_or_default::<crate::perf::SearchDebouncer>(deb_id);
            let (eff, w) = deb.poll(&query_snapshot, std::time::Instant::now(), immediate);
            (eff.to_owned(), w)
        });
        if let Some(w) = wait {
            crate::perf::request_repaint_after(w);
        }
        let key = (
            settled.clone(),
            self.doc_search_case,
            self.doc_search_word,
            self.doc_search_regex,
            self.notebook.revision,
        );
        if self.doc_search_last == key {
            return;
        }
        self.doc_search_last = key;
        if settled.is_empty() {
            self.doc_search_hits.clear();
            self.doc_search_idx = 0;
            self.doc_search_err = None;
            return;
        }
        let opts = crate::engine::search::SearchOpts {
            match_case: self.doc_search_case,
            whole_word: self.doc_search_word,
            regex: self.doc_search_regex,
        };
        match crate::engine::search::search_notebook(&self.notebook, &settled, opts) {
            Ok(hits) => {
                self.doc_search_hits = hits;
                self.doc_search_idx = self
                    .doc_search_idx
                    .min(self.doc_search_hits.len().saturating_sub(1));
                self.doc_search_err = None;
            }
            Err(e) => {
                self.doc_search_hits.clear();
                self.doc_search_idx = 0;
                self.doc_search_err = Some(e);
            }
        }
    }

    pub fn refresh_search(&mut self) {
        let key = (
            self.doc_search_query.clone(),
            self.doc_search_case,
            self.doc_search_word,
            self.doc_search_regex,
            self.notebook.revision,
        );
        if self.doc_search_last == key {
            return;
        }
        self.doc_search_last = key;
        if self.doc_search_query.is_empty() {
            self.doc_search_hits.clear();
            self.doc_search_idx = 0;
            self.doc_search_err = None;
            return;
        }
        let opts = crate::engine::search::SearchOpts {
            match_case: self.doc_search_case,
            whole_word: self.doc_search_word,
            regex: self.doc_search_regex,
        };
        match crate::engine::search::search_notebook(&self.notebook, &self.doc_search_query, opts) {
            Ok(hits) => {
                self.doc_search_hits = hits;
                self.doc_search_idx = self
                    .doc_search_idx
                    .min(self.doc_search_hits.len().saturating_sub(1));
                self.doc_search_err = None;
            }
            Err(e) => {
                self.doc_search_hits.clear();
                self.doc_search_idx = 0;
                self.doc_search_err = Some(e);
            }
        }
    }

    pub fn next_search_hit(&mut self) {
        if !self.doc_search_hits.is_empty() {
            self.doc_search_idx = (self.doc_search_idx + 1) % self.doc_search_hits.len();
        }
    }

    pub fn prev_search_hit(&mut self) {
        if !self.doc_search_hits.is_empty() {
            let n = self.doc_search_hits.len();
            self.doc_search_idx = (self.doc_search_idx + n - 1) % n;
        }
    }

    /// A cheap number that changes whenever the content does (counts and revision counters; no
    /// serialisation).
    fn content_fingerprint(&self) -> u64 {
        let mut h: u64 = self.notebook.revision ^ (self.notebook.pages.len() as u64) << 32;
        for p in &self.notebook.pages {
            h = h.rotate_left(5)
                ^ p.dirty_gen
                ^ p.ink_rev.wrapping_mul(31)
                ^ p.shape_rev.wrapping_mul(131)
                ^ ((p.strokes.len()
                    + p.text_boxes.len() * 3
                    + p.images.len() * 7
                    + p.shapes.len() * 11) as u64);
            if let Some(s) = p.strokes.last() {
                h = h.rotate_left(3) ^ s.samples.len() as u64;
            }
        }
        h
    }

    /// Called every frame: notes when the content last changed, for the save debounce.
    pub fn track_edits(&mut self, now: Instant) {
        if !self.dirty {
            self.dirty_since = None;
            return;
        }
        if !self.unhydrated_pages.is_empty()
            && let Some(pg) = self.notebook.pages.get(self.active_page)
        {
            self.locally_edited_pages.insert(pg.id);
        }
        let fp = self.content_fingerprint();
        if fp != self.edit_fp {
            self.edit_fp = fp;
            self.edit_changed = now;
        }
        self.dirty_since.get_or_insert(now);
    }

    /// Unsaved changes have waited long enough: the writing paused, or it has gone on for a while.
    /// After a failed save (a full disk, a missing drive) the next try waits.
    pub fn save_due(&self, now: Instant) -> bool {
        if matches!(self.save_status, SaveStatus::Failed { .. })
            && now.duration_since(self.last_saved) < SAVE_RETRY
        {
            return false;
        }
        now.duration_since(self.edit_changed) >= SAVE_QUIET
            || self
                .dirty_since
                .is_some_and(|s| now.duration_since(s) >= SAVE_LONGEST)
    }

    pub fn new(notebook: Notebook, assets: NotebookAssets) -> Self {
        let count = notebook.pages.len();
        let saved_rev = notebook.revision;
        let is_protected = crate::model::lock::is_protected(&notebook_archive_path(notebook.id));
        Self {
            notebook,
            assets,
            undo: UndoStack::default(),
            pdf_view: Default::default(),
            redaction: Default::default(),
            active_page: 0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            dirty: false,
            last_saved: Instant::now(),
            saved_rev,
            save_status: SaveStatus::Saved { rev: saved_rev },
            edit_fp: 0,
            edit_changed: Instant::now(),
            dirty_since: None,
            quadtrees: vec![None; count],
            lasso: LassoSelection::default(),
            lasso_polygon: Vec::new(),
            lasso_guides: Vec::new(),
            lasso_drag: None,
            active_text_box_id: None,
            active_sticky_id: None,
            textures: HashMap::default(),
            texture_used: HashMap::default(),
            pending_images: HashMap::default(),
            failed_images: HashMap::default(),
            thumb_images: HashMap::default(),
            pending_thumb_images: HashMap::default(),
            doc_search_open: false,
            doc_search_query: String::new(),
            doc_search_case: false,
            doc_search_word: false,
            doc_search_regex: false,
            doc_search_hits: Vec::new(),
            doc_search_idx: 0,
            doc_search_last: (String::new(), false, false, false, u64::MAX),
            doc_search_err: None,
            doc_panel_search_key: (String::new(), u64::MAX),
            doc_panel_search_hits: Vec::new(),
            markups_cache_rev: u64::MAX,
            markups_cache_rows: Vec::new(),
            is_protected,
            insert_space_divider_y: None,
            stroke_node_edit: false,
            unhydrated_pages: HashSet::default(),
            locally_edited_pages: HashSet::default(),
            layout_version: 0,
            virtual_layout: Default::default(),
            nav_back_stack: Vec::new(),
            nav_forward_stack: Vec::new(),
            fit: Some(0.0),
            flip: None,
        }
    }

    /// The sound of a recording, read from the notebook file if that has not happened yet.
    pub fn sound_of(&mut self, clip: uuid::Uuid) -> Option<std::sync::Arc<Vec<u8>>> {
        let clip = self.notebook.audio_clips.iter().find(|c| c.id == clip)?;
        self.assets.files.materialize_lazy(&clip.asset_name)
    }

    pub fn jump_to_page_with_history(&mut self, target_page: usize) {
        let max_p = self.notebook.pages.len().saturating_sub(1);
        let dest = target_page.min(max_p);
        if dest != self.active_page {
            self.nav_back_stack
                .push((self.active_page, self.pan_x, self.pan_y, self.zoom));
            if self.nav_back_stack.len() > 64 {
                self.nav_back_stack.remove(0);
            }
            self.nav_forward_stack.clear();
            self.go_to_page(dest);
        }
    }

    pub fn navigate_back(&mut self) -> Option<usize> {
        let (page, px, py, z) = self.nav_back_stack.pop()?;
        self.nav_forward_stack
            .push((self.active_page, self.pan_x, self.pan_y, self.zoom));
        let max_p = self.notebook.pages.len().saturating_sub(1);
        self.go_to_page(page.min(max_p));
        self.pan_x = px;
        self.pan_y = py;
        self.zoom = z.clamp(0.25, 6.0);
        Some(self.active_page + 1)
    }

    pub fn navigate_forward(&mut self) -> Option<usize> {
        let (page, px, py, z) = self.nav_forward_stack.pop()?;
        self.nav_back_stack
            .push((self.active_page, self.pan_x, self.pan_y, self.zoom));
        let max_p = self.notebook.pages.len().saturating_sub(1);
        self.go_to_page(page.min(max_p));
        self.pan_x = px;
        self.pan_y = py;
        self.zoom = z.clamp(0.25, 6.0);
        Some(self.active_page + 1)
    }

    pub fn trash_page(&mut self, index: usize) {
        let pages = &self.notebook.pages;
        if pages.len() < 2 || index >= pages.len() {
            return;
        }
        let link_targets = pages[index]
            .pdf_links
            .iter()
            .map(|link| {
                link.target_page_index
                    .and_then(|i| pages.get(i))
                    .map(|p| p.id)
            })
            .collect();
        let page = self.notebook.pages.remove(index);
        self.notebook
            .deleted_pages
            .push(crate::model::document::DeletedPage {
                index,
                page,
                link_targets,
            });
        self.notebook.remap_destinations(|n| {
            if n == index {
                None
            } else {
                Some(n - usize::from(n > index))
            }
        });
        if index < self.quadtrees.len() {
            self.quadtrees.remove(index);
        }
        self.lasso.clear();
        self.go_to_page(self.active_page - usize::from(self.active_page > index));
        self.notebook.touch();
        self.dirty = true;
    }

    pub fn recover_page(&mut self, entry: usize) {
        if entry >= self.notebook.deleted_pages.len() {
            return;
        }
        let deleted = self.notebook.deleted_pages.remove(entry);
        let index = deleted.index.min(self.notebook.pages.len());
        self.notebook
            .remap_destinations(|n| Some(n + usize::from(n >= index)));
        self.notebook.pages.insert(index, deleted.page);
        let targets: Vec<_> = deleted
            .link_targets
            .iter()
            .map(|target| {
                target.and_then(|id| self.notebook.pages.iter().position(|page| page.id == id))
            })
            .collect();
        for (link, target) in std::sync::Arc::make_mut(&mut self.notebook.pages[index].pdf_links)
            .iter_mut()
            .zip(targets)
        {
            link.target_page_index = target;
        }
        self.quadtrees.insert(index, None);
        self.lasso.clear();
        self.go_to_page(index);
        self.notebook.touch();
        self.dirty = true;
    }

    /// How far to scroll for the top of this page.
    pub fn top_of(&self, page: usize) -> f32 {
        use crate::model::document::ScrollDirection;
        if self.notebook.scroll_direction != ScrollDirection::Vertical {
            return 0.0;
        }
        let pages = &self.notebook.pages;
        let layout = self.notebook.layout_mode;
        let high = |i: usize| pages[i].effective_dimensions_mm().1;
        let mut top = 0.0;
        let mut at = 0;
        // Pages that lie side by side are one row.
        while at < layout.spread(page, pages.len()).0 {
            let (a, b) = layout.spread(at, pages.len());
            let row = b.map_or(high(a), |b| high(a).max(high(b)));
            top += row * self.zoom * crate::ui::canvas::BASE_PX_PER_MM
                + crate::ui::canvas::PAGE_GAP_PX;
            at = b.unwrap_or(a) + 1;
        }
        -top
    }

    pub fn go_to_page(&mut self, target: usize) {
        self.flip = None;
        self.active_page = target.min(self.notebook.pages.len().saturating_sub(1));
        if self.notebook.kind != crate::model::document::DocumentKind::Whiteboard {
            self.pan_x = 0.;
            self.pan_y = self.top_of(self.active_page);
        }
    }

    /// Moves this height of the page, in millimetres, to the upper third of the window.
    pub fn show_height(&mut self, mm: f32) {
        let vertical =
            self.notebook.scroll_direction == crate::model::document::ScrollDirection::Vertical;
        if vertical && self.notebook.kind != crate::model::document::DocumentKind::Whiteboard {
            let above = (mm - 40.0).max(0.0);
            self.pan_y -= above * self.zoom * crate::ui::canvas::BASE_PX_PER_MM;
        }
    }

    /// Turn to the next or the previous page, or spread where two pages lie side by side.
    pub fn turn_page(&mut self, forward: bool) {
        use crate::model::document::ScrollDirection;
        let (layout, count) = (self.notebook.layout_mode, self.notebook.pages.len());
        let scrolls = self.notebook.scroll_direction == ScrollDirection::Vertical;
        let from = if scrolls {
            // What is at the top counts, not what is in the middle.
            let (row, inside) = self.virtual_layout.row_at_top(self.pan_y);
            if !forward && inside > 40.0 {
                return self.go_to_page(row);
            }
            row
        } else {
            self.active_page
        };
        if let Some(to) = layout.turned(from, count, forward) {
            self.go_to_page(to);
            self.flip = (!scrolls).then(|| crate::ui::canvas::flip::Flip::new(from, to));
        }
    }

    /// Lay the pages out in another way and stay at the same page.
    pub fn set_layout(
        &mut self,
        layout: crate::model::document::PageLayoutMode,
        scrolling: crate::model::document::ScrollDirection,
    ) {
        self.notebook.layout_mode = layout;
        self.notebook.scroll_direction = scrolling;
        self.fit = Some(0.0);
        self.dirty = true;
        self.go_to_page(self.active_page);
    }

    /// "3", or "2–3" where two pages lie side by side.
    pub fn page_label(&self) -> String {
        let count = self.notebook.pages.len();
        match self.notebook.layout_mode.spread(self.active_page, count) {
            (a, Some(b)) => format!("{}–{}", a + 1, b + 1),
            (a, None) => (a + 1).to_string(),
        }
    }

    pub fn invalidate_quadtree(&mut self, page_idx: usize) {
        if !self.unhydrated_pages.is_empty()
            && let Some(pg) = self.notebook.pages.get(page_idx)
        {
            self.locally_edited_pages.insert(pg.id);
        }
        if self.quadtrees.len() <= page_idx {
            self.quadtrees.resize(self.notebook.pages.len(), None);
        }
        if let Some(slot) = self.quadtrees.get_mut(page_idx) {
            *slot = None;
        }
    }

    pub fn ensure_quadtree(&mut self, page_idx: usize) -> &StrokeQuadtree {
        if self.quadtrees.len() != self.notebook.pages.len() {
            self.quadtrees.resize(self.notebook.pages.len(), None);
        }
        let idx = page_idx.min(self.notebook.pages.len().saturating_sub(1));
        if let Some(slot) = self.quadtrees.get_mut(idx) {
            let page = &self.notebook.pages[idx];
            return slot.get_or_insert_with(|| {
                let (w, h) = page.effective_dimensions_mm();
                StrokeQuadtree::build(w, h, &page.strokes)
            });
        }
        static EMPTY_QT: std::sync::LazyLock<StrokeQuadtree> =
            std::sync::LazyLock::new(|| StrokeQuadtree::build(210.0, 297.0, &[]));
        &EMPTY_QT
    }

    /// Whether the page contains its original data and accepts edits.
    pub fn page_is_ready(&self, page_idx: usize) -> bool {
        self.notebook
            .pages
            .get(page_idx)
            .is_some_and(|page| !self.unhydrated_pages.contains(&page.id))
    }

    /// Add a stroke to a loaded page and update the spatial index in place.
    pub fn append_stroke(&mut self, page_idx: usize, stroke: crate::model::ink::Stroke) {
        if !self.page_is_ready(page_idx) {
            return;
        }
        let tree = self.quadtrees.get_mut(page_idx).and_then(|q| q.take());
        let Some(page) = self.notebook.pages.get_mut(page_idx) else {
            return;
        };
        let index = page.strokes.len();
        let aabb = stroke.aabb;
        self.undo.push_stroke(page_idx, page.id, stroke.clone());
        page.strokes.push(stroke);
        page.bump_ink();
        self.notebook.touch();
        self.dirty = true;
        if let Some(mut t) = tree
            && aabb.is_valid()
            && t.covers(&aabb)
            && let Some(slot) = self.quadtrees.get_mut(page_idx)
        {
            t.insert(index, aabb);
            *slot = Some(t);
        }
    }

    pub fn push_undo_snapshot(&mut self, page_idx: usize) {
        if let Some(page) = self.notebook.pages.get(page_idx).cloned() {
            if !self.unhydrated_pages.is_empty() {
                self.locally_edited_pages.insert(page.id);
            }
            self.undo.push(page_idx, page);
            self.notebook.touch();
            self.dirty = true;
            self.invalidate_quadtree(page_idx);
        }
    }

    /// The texture for an embedded image that is drawn this frame, decoded on a background thread the
    /// first time it is asked for (None until it is ready; the canvas draws a placeholder meanwhile).
    /// Asking marks the texture as on screen, which protects it from eviction.
    pub fn resolve_image_texture(
        &mut self,
        ctx: &egui::Context,
        asset_name: &str,
    ) -> Option<TextureHandle> {
        self.image_texture(ctx, asset_name, true)
    }

    /// Starts decoding an image that will be needed soon (a page just off screen) without marking it
    /// as on screen. Starts nothing once the cache is full, so prefetching can never push out what is
    /// on screen or thrash against itself.
    pub fn prefetch_image_texture(&mut self, ctx: &egui::Context, asset_name: &str) {
        let _ = self.image_texture(ctx, asset_name, false);
    }

    /// Marks an already-uploaded image texture as drawn in this pass (no-op if it is not cached).
    pub fn mark_image_drawn(&mut self, asset_name: &str, now: u64) {
        if let Some(u) = self.texture_used.get_mut(asset_name) {
            *u = (*u).max(now);
        } else if self.textures.contains_key(asset_name) {
            self.texture_used.insert(asset_name.to_owned(), now);
        }
    }

    fn image_texture(
        &mut self,
        ctx: &egui::Context,
        asset_name: &str,
        draw: bool,
    ) -> Option<TextureHandle> {
        use crate::engine::asyncload::{Done, FULL_IMAGE_SIDE, Job, Loader};
        let now = ctx.cumulative_pass_nr();
        if let Some(tex) = self.textures.get(asset_name) {
            let tex = tex.clone();
            if draw {
                self.mark_image_drawn(asset_name, now);
            }
            return Some(tex);
        }
        if self
            .failed_images
            .get(asset_name)
            .is_some_and(|t| t.elapsed() < IMAGE_RETRY_AFTER)
        {
            return None;
        }
        let _t = crate::perf::scope(crate::perf::Metric::Images);
        let id = self.notebook.id;
        // At most two textures are created per frame: uploading a large image takes a few ms.
        if let Some(used) = upload_slot(ctx, "image_uploads", 2, now) {
            let finished = Loader::global().take(|d| {
                matches!(d, Done::Image { doc, name, max_side, .. }
                    if *doc == id && name == asset_name && *max_side == FULL_IMAGE_SIDE)
            });
            if let Some(Done::Image { image, .. }) = finished.into_iter().next() {
                self.pending_images.remove(asset_name);
                let Some(image) = image else {
                    self.failed_images
                        .insert(asset_name.to_owned(), Instant::now());
                    return None;
                };
                let img = crate::engine::pdf_view::clamp_color_image(
                    image,
                    crate::engine::pdf_view::MAX_GPU_TEXTURE_SIDE,
                );
                let new_bytes = img.resolution()[0]
                    .saturating_mul(img.resolution()[1])
                    .saturating_mul(4);
                self.evict_image_textures(asset_name, new_bytes, now);
                let Some(handle) = crate::engine::pdf_view::safe_load_texture(
                    ctx,
                    format!("asset_{}_{}", id, asset_name),
                    img,
                    egui::TextureOptions::LINEAR,
                ) else {
                    self.failed_images
                        .insert(asset_name.to_owned(), Instant::now());
                    return None;
                };
                self.failed_images.remove(asset_name);
                self.textures.insert(asset_name.to_owned(), handle.clone());
                // A prefetched texture ranks after everything on screen but before older idle ones.
                self.texture_used.insert(
                    asset_name.to_owned(),
                    if draw { now } else { now.saturating_sub(2) },
                );
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique("image_uploads"), (now, used + 1)));
                return Some(handle);
            }
        } else {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
        if !draw && self.image_cache_full() {
            return None;
        }
        let stale = self
            .pending_images
            .get(asset_name)
            .is_none_or(|t| t.elapsed() > IMAGE_RESUBMIT_AFTER);
        if stale && let Some(bytes) = self.assets.files.get_arc(asset_name) {
            self.pending_images
                .insert(asset_name.to_owned(), Instant::now());
            Loader::global().submit(Job::Image {
                doc: id,
                name: asset_name.to_owned(),
                bytes: bytes.clone(),
                max_side: FULL_IMAGE_SIDE,
            });
        }
        None
    }

    fn image_cache_full(&self) -> bool {
        self.textures.len() >= MAX_TAB_IMAGE_TEXTURES
            || self.textures.values().map(texture_bytes).sum::<usize>() >= MAX_TAB_IMAGE_BYTES
    }

    /// Makes room for a `new_bytes` texture named `keep`: drops the least recently drawn textures that
    /// are not on screen. What is on screen is never dropped, even when it alone exceeds the budget
    /// (dropping it only makes it decode again next frame, an endless loop that blanks the page).
    fn evict_image_textures(&mut self, keep: &str, new_bytes: usize, now: u64) {
        let mut total: usize = self.textures.values().map(texture_bytes).sum();
        while self.textures.len() >= MAX_TAB_IMAGE_TEXTURES
            || total.saturating_add(new_bytes) > MAX_TAB_IMAGE_BYTES
        {
            let victim = self
                .textures
                .keys()
                .filter(|k| k.as_str() != keep)
                .map(|k| (self.texture_used.get(k).copied().unwrap_or(0), k))
                .filter(|(used, _)| !crate::engine::pdf_view::is_pinned(*used, now))
                .min_by_key(|(used, _)| *used)
                .map(|(_, k)| k.clone());
            let Some(victim) = victim else { break };
            if let Some(old) = self.textures.remove(&victim) {
                total = total.saturating_sub(texture_bytes(&old));
            }
            self.texture_used.remove(&victim);
        }
        let textures = &self.textures;
        self.texture_used.retain(|k, _| textures.contains_key(k));
    }

    /// A small (sidebar-size) texture of an image, decoded in the background the first time it is
    /// asked for. Marks it as drawn this pass.
    pub fn resolve_thumb_image(
        &mut self,
        ctx: &egui::Context,
        asset_name: &str,
    ) -> Option<egui::TextureId> {
        use crate::engine::asyncload::{Done, Job, Loader, THUMB_IMAGE_SIDE};
        let now = ctx.cumulative_pass_nr();
        if let Some((tex, used)) = self.thumb_images.get_mut(asset_name) {
            *used = (*used).max(now);
            return Some(tex.id());
        }
        if self
            .failed_images
            .get(asset_name)
            .is_some_and(|t| t.elapsed() < IMAGE_RETRY_AFTER)
        {
            return None;
        }
        let id = self.notebook.id;
        if let Some(used) = upload_slot(ctx, "thumb_image_uploads", 6, now) {
            let finished = Loader::global().take(|d| {
                matches!(d, Done::Image { doc, name, max_side, .. }
                    if *doc == id && name == asset_name && *max_side == THUMB_IMAGE_SIDE)
            });
            if let Some(Done::Image { image, .. }) = finished.into_iter().next() {
                self.pending_thumb_images.remove(asset_name);
                let Some(image) = image else {
                    self.failed_images
                        .insert(asset_name.to_owned(), Instant::now());
                    return None;
                };
                while self.thumb_images.len() >= MAX_TAB_THUMB_IMAGES {
                    let victim = self
                        .thumb_images
                        .iter()
                        .filter(|(k, (_, used))| {
                            k.as_str() != asset_name
                                && !crate::engine::pdf_view::is_pinned(*used, now)
                        })
                        .min_by_key(|(_, (_, used))| *used)
                        .map(|(k, _)| k.clone());
                    let Some(victim) = victim else { break };
                    self.thumb_images.remove(&victim);
                }
                let handle = crate::engine::pdf_view::safe_load_texture(
                    ctx,
                    format!("asset_thumb_{}_{}", id, asset_name),
                    image,
                    egui::TextureOptions::LINEAR,
                )?;
                let tex_id = handle.id();
                self.thumb_images
                    .insert(asset_name.to_owned(), (handle, now));
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique("thumb_image_uploads"), (now, used + 1))
                });
                return Some(tex_id);
            }
        } else {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
        let stale = self
            .pending_thumb_images
            .get(asset_name)
            .is_none_or(|t| t.elapsed() > IMAGE_RESUBMIT_AFTER);
        if stale && let Some(bytes) = self.assets.files.get_arc(asset_name) {
            self.pending_thumb_images
                .insert(asset_name.to_owned(), Instant::now());
            Loader::global().submit(Job::Image {
                doc: id,
                name: asset_name.to_owned(),
                bytes: bytes.clone(),
                max_side: THUMB_IMAGE_SIDE,
            });
        }
        None
    }

    /// Forgets every decoded image texture of this document (memory trim, inactive tab, reload).
    pub fn clear_image_textures(&mut self) {
        self.textures.clear();
        self.textures.shrink_to_fit();
        self.texture_used.clear();
        self.texture_used.shrink_to_fit();
        self.pending_images.clear();
        self.thumb_images.clear();
        self.thumb_images.shrink_to_fit();
        self.pending_thumb_images.clear();
    }

    /// Drops every cached decode of one image (its bytes changed or it was removed).
    pub fn forget_image(&mut self, asset_name: &str) {
        self.textures.remove(asset_name);
        self.texture_used.remove(asset_name);
        self.pending_images.remove(asset_name);
        self.failed_images.remove(asset_name);
        self.thumb_images.remove(asset_name);
        self.pending_thumb_images.remove(asset_name);
    }
}

/// Per-document cap on full-size image textures (exceeded only by what is on screen at once).
const MAX_TAB_IMAGE_TEXTURES: usize = 24;
const MAX_TAB_IMAGE_BYTES: usize = 24 * 1024 * 1024;
/// Sidebar thumbnails are at most 256 px (256 KiB each), so 96 of them stay under 24 MiB.
const MAX_TAB_THUMB_IMAGES: usize = 96;
/// A decode that has not come back by then is asked for again (it may have been dropped by a full queue).
const IMAGE_RESUBMIT_AFTER: std::time::Duration = std::time::Duration::from_secs(3);
/// A file that failed to decode is retried after this long (it may have been replaced or synced).
const IMAGE_RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

fn texture_bytes(h: &TextureHandle) -> usize {
    let s = h.resolution();
    s[0].saturating_mul(s[1]).saturating_mul(4)
}

/// Per-frame upload budget shared by every document: `Some(used so far)` while a slot is free.
fn upload_slot(ctx: &egui::Context, key: &str, max: u8, now: u64) -> Option<u8> {
    let id = egui::Id::unique(key);
    let (frame, used): (u64, u8) = ctx.data(|d| d.get_temp(id)).unwrap_or((0, 0));
    let used = if frame == now { used } else { 0 };
    (used < max).then_some(used)
}
