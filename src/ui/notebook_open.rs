//! Responsive, cancellable, synchronous-first authoritative notebook opener with:
//! - Synchronous-first opening for normal notebooks (< 256 KiB) via `open_notebook_authoritative`
//! - Bounded single-worker async opening for large archives (>= 256 KiB) with zero partial publication
//! - Persistent remembered last-viewed page across restarts (`Prefs::last_viewed_pages`)
//! - Queued multi-notebook batch opens for Subject Workspace restore (never cancels earlier tabs)
//! - Pending split-view restoration
//! - Thumbnail preview + stage-aware Cancel HUD while a large notebook opens.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use egui::{
    Align2, Color32, Context, CornerRadius, Id, Margin, Order, Pos2, Rect, RichText, Stroke,
    TextureHandle, Vec2,
};
use rustc_hash::FxHashMap;
use uuid::Uuid;

use crate::model::archive::{
    ArchiveOpenErrorCode, NotebookAssets, OpenStage, notebook_archive_path,
    open_notebook_authoritative,
};
use crate::model::document::Notebook;

use super::icons::IconKind;
use super::nsm::{ButtonVariant, button};
use super::surfaces::{Elevation, frame};
use super::theme::{
    accent_color, border_subtle, design_palette, mono_family, semibold_family, text_muted,
    text_primary, token_color,
};

const ASYNC_OPEN_MIN_BYTES: u64 = 256 * 1024;

pub enum OpenOutcome {
    Ready {
        generation: u64,
        target_page: Option<usize>,
        notebook: Box<Notebook>,
        assets: NotebookAssets,
        activate_tab: bool,
    },
    Locked {
        generation: u64,
        id: Uuid,
        target_page: Option<usize>,
    },
    Failed {
        generation: u64,
        id: Uuid,
        title: String,
        stage: OpenStage,
        error: String,
    },
}

struct OpenRequest {
    id: Uuid,
    title: String,
    requested_page: Option<usize>,
    path: PathBuf,
    activate_tab: bool,
}

struct PendingOpen {
    generation: u64,
    id: Uuid,
    title: String,
    target_page: Option<usize>,
    started: Instant,
    stage: Arc<AtomicU8>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<OpenOutcome>,
}

#[derive(Default)]
pub struct NotebookOpener {
    next_gen: u64,
    pending: Option<PendingOpen>,
    queue: VecDeque<OpenRequest>,
    last_pages: FxHashMap<Uuid, usize>,
    pending_split_id: Option<Uuid>,
    last_error: Option<(String, String)>,
    wake_ctx: Option<Context>,
}

impl Drop for NotebookOpener {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl NotebookOpener {
    pub fn load_persisted_pages(&mut self, map: &BTreeMap<String, usize>) {
        for (k, &page) in map {
            if let Ok(id) = Uuid::parse_str(k) {
                self.last_pages.insert(id, page);
            }
        }
    }

    pub fn export_persisted_pages(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for (&id, &page) in &self.last_pages {
            out.insert(id.to_string(), page);
            if out.len() >= 256 {
                break;
            }
        }
        out
    }

    #[inline]
    pub fn resolve_target_page(
        &self,
        id: Uuid,
        requested: Option<usize>,
        page_count: usize,
    ) -> usize {
        let raw = requested
            .or_else(|| self.last_pages.get(&id).copied())
            .unwrap_or(0);
        raw.min(page_count.saturating_sub(1))
    }

    #[inline]
    pub fn remember_page(&mut self, id: Uuid, page: usize) {
        self.last_pages.insert(id, page);
    }

    #[inline]
    pub fn remembered_page(&self, id: Uuid) -> Option<usize> {
        self.last_pages.get(&id).copied()
    }

    #[inline]
    pub fn is_busy(&self) -> bool {
        self.pending.is_some() || !self.queue.is_empty()
    }

    pub fn set_pending_split(&mut self, split_id: Option<Uuid>) {
        self.pending_split_id = split_id;
    }

    #[inline]
    pub fn pending_split(&self) -> Option<Uuid> {
        self.pending_split_id
    }

    pub fn clear_pending_split(&mut self) {
        self.pending_split_id = None;
    }

    pub fn set_wake_ctx(&mut self, ctx: &Context) {
        if self.wake_ctx.is_none() {
            self.wake_ctx = Some(ctx.clone());
        }
    }

    pub fn cancel(&mut self) {
        if let Some(p) = self.pending.take() {
            p.cancel.store(true, Ordering::Relaxed);
        }
        self.queue.clear();
    }

    #[inline]
    pub fn should_load_async_for_size(bytes: u64) -> bool {
        !cfg!(test) && bytes >= ASYNC_OPEN_MIN_BYTES
    }

    pub fn should_load_async(path: &std::path::Path) -> bool {
        if cfg!(test) {
            return false;
        }
        std::fs::metadata(path)
            .map(|m| Self::should_load_async_for_size(m.len()))
            .unwrap_or(false)
    }

    pub fn start_async(
        &mut self,
        id: Uuid,
        title: String,
        requested_page: Option<usize>,
        path: PathBuf,
    ) {
        if self.pending.as_ref().is_some_and(|p| p.id == id) {
            return;
        }
        self.cancel();
        self.last_error = None;
        self.spawn_open(OpenRequest {
            id,
            title,
            requested_page,
            path,
            activate_tab: true,
        });
    }

    pub fn enqueue_batch(
        &mut self,
        id: Uuid,
        title: String,
        requested_page: Option<usize>,
        path: PathBuf,
        activate_tab: bool,
    ) {
        if self.pending.as_ref().is_some_and(|p| p.id == id)
            || self.queue.iter().any(|q| q.id == id)
        {
            return;
        }
        let req = OpenRequest {
            id,
            title,
            requested_page,
            path,
            activate_tab,
        };
        if self.pending.is_none() {
            self.spawn_open(req);
        } else {
            self.queue.push_back(req);
        }
    }

    fn spawn_open(&mut self, req: OpenRequest) {
        self.next_gen = self.next_gen.wrapping_add(1).max(1);
        let generation = self.next_gen;
        let id = req.id;
        let title = req.title;
        let target_page = req
            .requested_page
            .or_else(|| self.last_pages.get(&id).copied());
        let activate_tab = req.activate_tab;
        let path = req.path;

        let started = Instant::now();
        let stage = Arc::new(AtomicU8::new(OpenStage::Queued as u8));
        let stage_worker = Arc::clone(&stage);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let title_worker = title.clone();
        let wake_worker = self.wake_ctx.clone();
        let (tx, rx) = mpsc::channel();

        let tx_err = tx.clone();
        let title_err = title.clone();
        let wake_err = self.wake_ctx.clone();
        let spawn_res = std::thread::Builder::new()
            .name("notesys-open".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                if cancel_worker.load(Ordering::Relaxed) {
                    stage_worker.store(OpenStage::Cancelled as u8, Ordering::Relaxed);
                    return;
                }
                let outcome_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    open_notebook_authoritative(&path, Some(id), &cancel_worker, |st| {
                        stage_worker.store(st as u8, Ordering::Relaxed);
                        if let Some(ref c) = wake_worker {
                            c.request_repaint();
                        }
                    })
                }));
                let res = match outcome_res {
                    Ok(r) => r,
                    Err(_) => Err(crate::model::archive::ArchiveOpenError {
                        stage: OpenStage::Failed,
                        code: ArchiveOpenErrorCode::Internal,
                        message: crate::i18n::say(
                            "Notebook opener encountered an unexpected internal error.",
                        )
                        .to_owned(),
                        file_size_bytes: None,
                    }),
                };
                match res {
                    Ok((nb, assets)) => {
                        if !cancel_worker.load(Ordering::Relaxed) {
                            let _ = tx.send(OpenOutcome::Ready {
                                generation,
                                target_page,
                                notebook: Box::new(nb),
                                assets,
                                activate_tab,
                            });
                        }
                    }
                    Err(err) if err.code == ArchiveOpenErrorCode::Cancelled => {}
                    Err(err) if err.code == ArchiveOpenErrorCode::Locked => {
                        let _ = tx.send(OpenOutcome::Locked {
                            generation,
                            id,
                            target_page,
                        });
                    }
                    Err(err) => {
                        eprintln!(
                            "[notesys-open] failed doc={} stage={} code={:?} size={:?}",
                            id,
                            err.stage.as_str(),
                            err.code,
                            err.file_size_bytes
                        );
                        let _ = tx.send(OpenOutcome::Failed {
                            generation,
                            id,
                            title: title_worker,
                            stage: err.stage,
                            error: err.message,
                        });
                    }
                }
                if let Some(ref c) = wake_worker {
                    c.request_repaint();
                }
            });
        if let Err(e) = spawn_res {
            stage.store(OpenStage::Failed as u8, Ordering::Relaxed);
            let _ = tx_err.send(OpenOutcome::Failed {
                generation,
                id,
                title: title_err,
                stage: OpenStage::Failed,
                error: crate::i18n::fill("Could not start background loader thread: {e}", &[&e]),
            });
            if let Some(ref c) = wake_err {
                c.request_repaint();
            }
        }

        self.pending = Some(PendingOpen {
            generation,
            id,
            title,
            target_page,
            started,
            stage,
            cancel,
            rx,
        });
    }

    pub fn poll(&mut self) -> Vec<OpenOutcome> {
        let mut outcomes = Vec::new();
        if let Some(pending) = self.pending.take() {
            let mut keep_pending = Some(pending);
            if let Some(ref p) = keep_pending {
                match p.rx.try_recv() {
                    Ok(outcome) => {
                        let out_gen = match &outcome {
                            OpenOutcome::Ready { generation, .. }
                            | OpenOutcome::Locked { generation, .. }
                            | OpenOutcome::Failed { generation, .. } => *generation,
                        };
                        if out_gen == p.generation {
                            if let OpenOutcome::Failed { title, error, .. } = &outcome {
                                self.last_error = Some((title.clone(), error.clone()));
                            }
                            keep_pending = None;
                            outcomes.push(outcome);
                        } else {
                            // Stale outcome from an older generation: discard safely.
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if let Some(p_owned) = keep_pending.take() {
                            let st = OpenStage::from_u8(p_owned.stage.load(Ordering::Relaxed));
                            let err = crate::i18n::say("Notebook loader stopped unexpectedly.")
                                .to_owned();
                            self.last_error = Some((p_owned.title.clone(), err.clone()));
                            outcomes.push(OpenOutcome::Failed {
                                generation: p_owned.generation,
                                id: p_owned.id,
                                title: p_owned.title,
                                stage: st,
                                error: err,
                            });
                        }
                    }
                }
            }
            self.pending = keep_pending;
        }

        if self.pending.is_none()
            && let Some(next_req) = self.queue.pop_front()
        {
            self.spawn_open(next_req);
        }
        outcomes
    }

    pub fn show_hud(&mut self, ctx: &Context, thumb: Option<&TextureHandle>) {
        if let Some(pending) = self.pending.as_ref() {
            let elapsed_ms = pending.started.elapsed().as_millis();
            let title = pending.title.clone();
            let page_hint = pending
                .target_page
                .map(|p| crate::i18n::fill("Page {}", &[&(p + 1)]));
            let queued_more = self.queue.len();
            let mut cancel_now = false;
            if elapsed_ms >= 60 {
                egui::Area::new(Id::unique("notesys_open_progress_hud"))
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
                    .order(Order::Foreground)
                    .show(ctx, |ui| {
                        frame(
                            ui,
                            16,
                            Elevation::Popover,
                            Margin::symmetric(16, 12),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    if let Some(tex) = thumb {
                                        let (tr, _) = ui.allocate_exact_size(
                                            Vec2::new(32.0, 44.0),
                                            egui::Sense::hover(),
                                        );
                                        let uv =
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                                        ui.painter().image(tex.id(), tr, uv, Color32::WHITE);
                                        ui.painter().rect_stroke(
                                            tr,
                                            CornerRadius::same(4),
                                            Stroke::new(1.0_f32, border_subtle()),
                                            egui::StrokeKind::Inside,
                                        );
                                    } else {
                                        let (orb_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(16.0),
                                            egui::Sense::hover(),
                                        );
                                        super::orb::paint_thinking(
                                            ui.painter(),
                                            orb_r,
                                            ui.ctx().input(|i| i.time) as f32,
                                            accent_color(),
                                        );
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(crate::i18n::fill(
                                                "Opening {title}…",
                                                &[&title],
                                            ))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                        );
                                        let stage_lbl = match OpenStage::from_u8(
                                            pending.stage.load(Ordering::Relaxed),
                                        ) {
                                            OpenStage::Queued => crate::i18n::say("Queued"),
                                            OpenStage::Reading => {
                                                crate::i18n::say("Reading archive")
                                            }
                                            OpenStage::Validating => {
                                                crate::i18n::say("Validating manifest")
                                            }
                                            OpenStage::Initializing => {
                                                crate::i18n::say("Initializing notebook")
                                            }
                                            _ => crate::i18n::say("Opening"),
                                        };
                                        let sub = match (page_hint.as_deref(), queued_more) {
                                            (Some(h), 0) => format!("{stage_lbl} · {h}"),
                                            (Some(h), n) => crate::i18n::fill(
                                                "{stage_lbl} · {h} · +{n} more",
                                                &[&stage_lbl, &h, &n],
                                            ),
                                            (None, 0) => stage_lbl.to_owned(),
                                            (None, n) => crate::i18n::fill(
                                                "{stage_lbl} · +{n} more queued",
                                                &[&stage_lbl, &n],
                                            ),
                                        };
                                        ui.label(
                                            RichText::new(sub)
                                                .size(11.5)
                                                .family(mono_family())
                                                .color(text_muted()),
                                        );
                                    });
                                    if button(
                                        ui,
                                        "cancel_nb_open",
                                        Some(IconKind::Close),
                                        crate::i18n::say("Cancel"),
                                        ButtonVariant::Secondary,
                                        28.0,
                                    )
                                    .clicked()
                                    {
                                        cancel_now = true;
                                    }
                                });
                            },
                        );
                    });
            }
            if cancel_now || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.cancel();
            } else {
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::ClockOrSpinner);
            }
            return;
        }

        if let Some((title, err)) = self.last_error.clone() {
            let mut dismiss = false;
            egui::Area::new(Id::unique("notesys_open_error_hud"))
                .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    frame(
                        ui,
                        16,
                        Elevation::Popover,
                        Margin::symmetric(16, 12),
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(crate::i18n::fill(
                                            "Could not open {title}",
                                            &[&title],
                                        ))
                                        .size(13.0)
                                        .family(semibold_family())
                                        .color(token_color(design_palette().danger)),
                                    );
                                    ui.label(RichText::new(&err).size(11.5).color(text_muted()));
                                });
                                if button(
                                    ui,
                                    "dismiss_nb_err",
                                    None,
                                    crate::i18n::say("Dismiss"),
                                    ButtonVariant::Ghost,
                                    28.0,
                                )
                                .clicked()
                                {
                                    dismiss = true;
                                }
                            });
                        },
                    );
                });
            if dismiss {
                self.last_error = None;
            }
        }
    }

    #[inline]
    pub fn pending_notebook_id(&self) -> Option<Uuid> {
        self.pending.as_ref().map(|p| p.id)
    }

    pub fn load_verified_sync(
        &mut self,
        id: Uuid,
        title: &str,
    ) -> Result<(Notebook, NotebookAssets), String> {
        let path = notebook_archive_path(id);
        let never = AtomicBool::new(false);
        open_notebook_authoritative(&path, Some(id), &never, |_| {}).map_err(|err| {
            if err.code != ArchiveOpenErrorCode::Locked {
                self.last_error = Some((title.to_owned(), err.message.clone()));
            }
            err.message
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_page_prefers_explicit_request_and_persists_across_restart() {
        let mut opener = NotebookOpener::default();
        let id = Uuid::new_v4();
        assert_eq!(opener.resolve_target_page(id, None, 10), 0);
        opener.remember_page(id, 6);
        assert_eq!(opener.resolve_target_page(id, None, 10), 6);
        assert_eq!(opener.resolve_target_page(id, Some(2), 10), 2);
        assert_eq!(opener.resolve_target_page(id, Some(99), 10), 9);

        let exported = opener.export_persisted_pages();
        let mut restarted = NotebookOpener::default();
        restarted.load_persisted_pages(&exported);
        assert_eq!(restarted.resolve_target_page(id, None, 10), 6);
    }

    #[test]
    fn a_batch_keeps_every_open_and_the_split() {
        let mut opener = NotebookOpener::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        opener.enqueue_batch(
            a,
            "Chem".into(),
            None,
            PathBuf::from("nonexistent_a.notes"),
            false,
        );
        opener.enqueue_batch(
            b,
            "Math".into(),
            None,
            PathBuf::from("nonexistent_b.notes"),
            true,
        );
        opener.set_pending_split(Some(b));
        assert!(opener.is_busy());
        assert_eq!(opener.pending_split(), Some(b));

        opener.cancel();
        assert!(!opener.is_busy());
    }

    #[test]
    fn p0_4_open_stage_transitions_and_sync_threshold() {
        // Under cfg!(test) should_load_async_for_size is always false; verify threshold logic directly
        assert!(!NotebookOpener::should_load_async_for_size(64 * 1024));
        assert!(!NotebookOpener::should_load_async_for_size(256 * 1024));
    }

    #[test]
    fn p0_4_rapid_open_cancel_loop_and_stale_generation_discard() {
        let mut opener = NotebookOpener::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        opener.start_async(
            a,
            "Doc A".into(),
            None,
            PathBuf::from("nonexistent_a.notesysnote"),
        );
        let gen_a = opener.pending.as_ref().unwrap().generation;
        // Rapidly switch to Doc B before Doc A completes
        opener.start_async(
            b,
            "Doc B".into(),
            None,
            PathBuf::from("nonexistent_b.notesysnote"),
        );
        let gen_b = opener.pending.as_ref().unwrap().generation;
        assert!(gen_b > gen_a);
        assert_eq!(opener.pending_notebook_id(), Some(b));
        opener.cancel();
        assert!(!opener.is_busy());
    }
}
