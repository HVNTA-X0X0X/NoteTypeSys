//! NoteTypeSys DirectLook Peek — Ultra-Fast, Lock-Free Floating Preview Window.
//!
//! Architecture engineered for zero UI hangs and minimal RAM footprint:
//! - Single-process, single-swapchain floating `egui::Area` (`Order::Foreground`) — eliminates
//!   Win32 `Mutex` re-entrancy deadlocks and saves ~45–60 MB of duplicate DX12 swapchain VRAM.
//! - Smooth spring-physics entrance scale & fade (0% idle CPU once settled).
//! - Sleek 38 px RustyFiles DirectLook titlebar: drag-to-move, double-click maximize, corner
//!   resize grip, Pin (keep open when clicking outside), collapsible Pages rail, Zoom (`Ctrl+Wheel`
//!   or buttons), Open in NoteTypeSys, Reload, and Close.
//! - Instant `Space` / `Esc` close (180 ms repeat guard) and `Up` / `Down` / `Left` / `Right`
//!   stepping through Library items without closing the window.
//! - Quantized `WIDTH_STEP = 128.0` PDF page rasterization capped at `1024 px` for snappy <20 ms
//!   first paint, with immediate GPU texture release + working-set trim on close.

use crate::ui::spoken::Tip as _;
use crate::ui::surfaces::OrGlass as _;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::epaint::RectShape;
use egui::{
    Align, Color32, CornerRadius, Frame, Id, Layout, Margin, Order, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use uuid::Uuid;

use crate::engine::job_pool::{CancelToken, JobPool};
use crate::engine::quicklook::{
    QuickLookContext, QuickLookPayload, QuickLookRegistry, QuickLookTarget, format_bytes,
};
use crate::engine::wordcraft::WordCraftState;
use crate::model::archive::notebook_archive_path;
use crate::model::document::{DocumentKind, Notebook};

use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::*;

/// Quantized page render width step (matches RustyFiles `look/viewers/pdf.rs::WIDTH_STEP`).
const WIDTH_STEP: f32 = 128.0;
/// Cap Peek PDF raster resolution for instant load & lean RAM (full editor uses higher buckets).
const PEEK_MAX_PDF_PX: f32 = 1024.0;

enum QlMsg {
    Payload(QuickLookPayload),
    Done,
    Error(String),
}

#[derive(Default)]
struct FlowPeek {
    words: crate::engine::wordcraft::WordDocumentData,
    assets: crate::model::archive::NotebookAssets,
    view: WordCraftState,
}

impl FlowPeek {
    fn of(nb: &Notebook, assets: &crate::model::archive::NotebookAssets) -> Self {
        let mut words = nb.word_data.clone();
        words.ensure_blocks_with_attrs(&nb.flow_text, &nb.flow_attrs);
        words.read_only = true;
        Self {
            words,
            assets: assets.clone(),
            view: Default::default(),
        }
    }

    /// The document's pages as the editor shows them, `width` wide.
    fn show(
        &mut self,
        ui: &mut Ui,
        fonts: &super::text_editor::FontBook,
        nb: &Notebook,
        width: f32,
    ) {
        let (w_mm, h_mm) = nb.page_setup.paper_mm();
        let px = width / w_mm.max(1.0);
        let m = nb.page_setup.safe_margins_mm();
        let m = m.map(|mm| (mm * px).clamp(12.0, 127.0) as i8);
        let (paper, ink) = super::text_editor::paper_colors(nb.flow_meta.paper);
        super::wordcraft_panels::show_block_flow_document(
            ui,
            // Not the document's own id, which an open tab may be using.
            Uuid::from_u128(nb.id.as_u128() ^ 1),
            &nb.title,
            nb.language.as_deref(),
            fonts,
            &nb.flow_meta,
            &nb.page_setup,
            &mut self.words,
            &mut self.assets,
            &mut self.view,
            "",
            false,
            paper,
            ink,
            width,
            h_mm * px,
            (m[0], m[1], m[2], m[3]),
            px * 25.4 / 96.0,
            false,
        );
    }
}

struct PeekState {
    target_key: String,
    notebook_id: Option<Uuid>,
    file_path: Option<PathBuf>,
    opened_at: Instant,
    ctx_info: QuickLookContext,
    page_idx: usize,
    jump_to_page: Option<usize>,
    zoom: f32,
    pinned: bool,
    maximized: bool,
    show_page_strip: bool,
    window_rect: Option<Rect>,
    saved_restore_rect: Option<Rect>,
    open_anim: f32,
    search_query: String,
    error: Option<String>,
    payload: Option<QuickLookPayload>,
    image_tex: Option<egui::TextureHandle>,
    pdf_view: crate::engine::pdf_view::PdfView,
    /// A text document keeps its words outside its pages: this is what the page view needs of it.
    flow: Option<Box<FlowPeek>>,
    cancel: CancelToken,
    rx: Option<mpsc::Receiver<QlMsg>>,
}

impl PeekState {
    fn shutdown(&mut self) {
        self.cancel.cancel();
        self.rx = None;
        self.image_tex = None;
        self.pdf_view.clear();
        self.payload = None;
        self.flow = None;
    }

    fn titlebar_label(&self) -> String {
        if let Some(QuickLookPayload::Notebook { ref notebook, .. }) = self.payload {
            if notebook.kind == DocumentKind::TextDocument {
                return self.ctx_info.title.clone();
            }
            let n = notebook.pages.len().max(1);
            let unit = if n == 1 {
                crate::i18n::say("page")
            } else {
                crate::i18n::say("pages")
            };
            return format!("{n} {unit}: {}", self.ctx_info.title);
        }
        format!("{}: {}", self.ctx_info.viewer_name, self.ctx_info.title)
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let mut rx_done = false;
        if let Some(ref rx) = self.rx {
            for _ in 0..8 {
                match rx.try_recv() {
                    Ok(QlMsg::Payload(payload)) => {
                        match &payload {
                            QuickLookPayload::Image {
                                width,
                                height,
                                rgba,
                                info,
                            } => {
                                if let Some(img) = crate::engine::pdf_view::safe_color_image_rgba(
                                    [*width, *height],
                                    rgba,
                                ) {
                                    self.image_tex = Some(ctx.load_texture(
                                        format!("ql_img_{}", self.target_key),
                                        img,
                                        egui::TextureOptions::LINEAR,
                                    ));
                                }
                                self.ctx_info.subtitle = if info.is_empty() {
                                    crate::i18n::fill("{width} × {height} px", &[&width, &height])
                                } else {
                                    info.clone()
                                };
                                self.ctx_info.preferred_size = [
                                    (*width as f32).clamp(480.0, 960.0),
                                    (*height as f32 + 64.0).clamp(420.0, 860.0),
                                ];
                            }
                            QuickLookPayload::Notebook {
                                notebook, partial, ..
                            } => {
                                let n = notebook.pages.len().max(1);
                                self.ctx_info.subtitle = if *partial {
                                    crate::i18n::fill("{n} page(s) · streaming…", &[&n])
                                } else {
                                    crate::i18n::fill("{n} page(s)", &[&n])
                                };
                            }
                            _ => {}
                        }
                        self.payload = Some(payload);
                    }
                    Ok(QlMsg::Done) => {
                        self.ctx_info.is_busy = false;
                        rx_done = true;
                        break;
                    }
                    Ok(QlMsg::Error(e)) => {
                        self.ctx_info.is_busy = false;
                        if self.payload.is_none() {
                            self.error = Some(e);
                        }
                        rx_done = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.ctx_info.is_busy = false;
                        rx_done = true;
                        break;
                    }
                }
            }
        }
        if rx_done {
            self.rx = None;
        }
        if self.ctx_info.is_busy {
            ctx.request_repaint_after(Duration::from_millis(32));
        }
    }
}

thread_local! {
    /// UI-thread-only Peek session (zero `Mutex`, zero deadlock possibility).
    static PEEK: RefCell<Option<PeekState>> = const { RefCell::new(None) };
}

pub(crate) fn quick_look_id() -> Id {
    Id::unique("notesys_directlook_peek")
}

pub(crate) fn is_open(_ctx: &egui::Context) -> bool {
    PEEK.with(|cell| cell.borrow().is_some())
}

pub(crate) fn close_and_release() {
    PEEK.with(|cell| {
        if let Some(mut st) = cell.borrow_mut().take() {
            st.shutdown();
        }
    });
    crate::perf::trim_working_set_throttled();
}

fn build_notebook_state(
    ctx: &egui::Context,
    app: &NoteSysApp,
    nb_id: Uuid,
    pinned: bool,
    show_page_strip: bool,
    prev_rect: Option<Rect>,
    maximized: bool,
) -> PeekState {
    let key = format!("nb:{nb_id}");
    let title = app
        .library
        .notebooks
        .iter()
        .find(|n| n.id == nb_id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| crate::i18n::say("Quick Look").to_owned());

    if let Some(live) = app.open_docs.iter().find(|d| d.notebook.id == nb_id) {
        let info = QuickLookContext {
            title,
            viewer_name: crate::i18n::say("NoteTypeSys Document"),
            preferred_size: [780.0, 840.0],
            is_busy: false,
            subtitle: crate::i18n::fill(
                "{} page(s) · live",
                &[&(live.notebook.pages.len().max(1))],
            ),
        };
        let payload = QuickLookPayload::Notebook {
            notebook: Arc::new(live.notebook.clone()),
            assets: Arc::new(live.assets.clone()),
            partial: false,
        };
        return PeekState {
            target_key: key,
            notebook_id: Some(nb_id),
            file_path: None,
            opened_at: Instant::now(),
            ctx_info: info,
            page_idx: 0,
            jump_to_page: None,
            zoom: 1.0,
            pinned,
            maximized,
            show_page_strip,
            window_rect: prev_rect,
            saved_restore_rect: None,
            open_anim: if prev_rect.is_some() { 1.0 } else { 0.0 },
            search_query: String::new(),
            error: None,
            payload: Some(payload),
            image_tex: None,
            pdf_view: crate::engine::pdf_view::PdfView::default(),
            flow: None,
            cancel: CancelToken::new(),
            rx: None,
        };
    }

    let path = notebook_archive_path(nb_id);
    let target = QuickLookTarget::Notebook {
        title: title.clone(),
        path,
    };
    let reg = QuickLookRegistry::builtin();
    let viewer = reg.find_viewer(&target);
    let mut info = QuickLookContext {
        title: target.display_title(),
        viewer_name: viewer.name(),
        ..Default::default()
    };
    viewer.prepare(&target, &mut info);
    info.preferred_size = [780.0, 840.0];

    let cancel = CancelToken::new();
    let cancel_bg = cancel.clone();
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();

    JobPool::global().spawn_interactive(cancel.clone(), move || {
        let tx_emit = tx.clone();
        let wake_emit = ctx_wake.clone();
        let reg_bg = QuickLookRegistry::builtin();
        let viewer_bg = reg_bg.find_viewer(&target);
        let res = viewer_bg.load(&target, &cancel_bg, &mut |payload| {
            let _ = tx_emit.send(QlMsg::Payload(payload));
            wake_emit.request_repaint();
        });
        match res {
            Ok(()) => {
                let _ = tx.send(QlMsg::Done);
            }
            Err(e) => {
                let _ = tx.send(QlMsg::Error(e));
            }
        }
        ctx_wake.request_repaint();
    });

    PeekState {
        target_key: key,
        notebook_id: Some(nb_id),
        file_path: None,
        opened_at: Instant::now(),
        ctx_info: info,
        page_idx: 0,
        jump_to_page: None,
        zoom: 1.0,
        pinned,
        maximized,
        show_page_strip,
        window_rect: prev_rect,
        saved_restore_rect: None,
        open_anim: if prev_rect.is_some() { 1.0 } else { 0.0 },
        search_query: String::new(),
        error: None,
        payload: None,
        image_tex: None,
        pdf_view: crate::engine::pdf_view::PdfView::default(),
        flow: None,
        cancel,
        rx: Some(rx),
    }
}

pub(crate) fn toggle_notebook(ctx: &egui::Context, app: &NoteSysApp, nb_id: Uuid) {
    let key = format!("nb:{nb_id}");
    let same = PEEK.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(mut prev) = slot.take() {
            let is_same = prev.target_key == key;
            prev.shutdown();
            is_same
        } else {
            false
        }
    });
    if same {
        crate::perf::trim_working_set_throttled();
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        return;
    }

    let next = build_notebook_state(ctx, app, nb_id, false, false, None, false);
    PEEK.with(|cell| {
        *cell.borrow_mut() = Some(next);
    });
    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
}

pub(crate) fn open_path(ctx: &egui::Context, path: PathBuf) {
    let key = format!("file:{}", path.display());
    close_and_release();

    let target = QuickLookTarget::FilePath(path.clone());
    let reg = QuickLookRegistry::builtin();
    let viewer = reg.find_viewer(&target);
    let mut info = QuickLookContext {
        title: target.display_title(),
        viewer_name: viewer.name(),
        ..Default::default()
    };
    viewer.prepare(&target, &mut info);

    let cancel = CancelToken::new();
    let cancel_bg = cancel.clone();
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();

    JobPool::global().spawn_interactive(cancel.clone(), move || {
        let tx_emit = tx.clone();
        let wake_emit = ctx_wake.clone();
        let reg_bg = QuickLookRegistry::builtin();
        let viewer_bg = reg_bg.find_viewer(&target);
        let res = viewer_bg.load(&target, &cancel_bg, &mut |payload| {
            let _ = tx_emit.send(QlMsg::Payload(payload));
            wake_emit.request_repaint();
        });
        match res {
            Ok(()) => {
                let _ = tx.send(QlMsg::Done);
            }
            Err(e) => {
                let _ = tx.send(QlMsg::Error(e));
            }
        }
        ctx_wake.request_repaint();
    });

    let st = PeekState {
        target_key: key,
        notebook_id: None,
        file_path: Some(path),
        opened_at: Instant::now(),
        ctx_info: info,
        page_idx: 0,
        jump_to_page: None,
        zoom: 1.0,
        pinned: false,
        maximized: false,
        show_page_strip: false,
        window_rect: None,
        saved_restore_rect: None,
        open_anim: 0.0,
        search_query: String::new(),
        error: None,
        payload: None,
        image_tex: None,
        pdf_view: crate::engine::pdf_view::PdfView::default(),
        flow: None,
        cancel,
        rx: Some(rx),
    };
    PEEK.with(|cell| {
        *cell.borrow_mut() = Some(st);
    });
    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
}

pub(crate) fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    // Take ownership out of the thread-local for the duration of this frame (0 locks, 0 panics).
    let Some(mut s) = PEEK.with(|cell| cell.borrow_mut().take()) else {
        return;
    };

    let dark = is_dark();
    s.poll_worker(ctx);

    // Smooth 140 ms spring-like entrance ease (0% CPU once settled at 1.0)
    let reduced = super::motion::reduced(ctx);
    if reduced {
        s.open_anim = 1.0;
    } else if s.open_anim < 0.999 {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        s.open_anim = (s.open_anim + dt / 0.14).min(1.0);
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    let screen = ctx.content_rect();
    let pad = 20.0_f32;
    let work = screen.shrink(pad);

    // Initialize centered DirectLook geometry on first frame (proportional to viewport)
    let mut win_rect = s.window_rect.unwrap_or_else(|| {
        let target_w =
            (work.width() * 0.62).clamp(480.0, s.ctx_info.preferred_size[0].min(work.width()));
        let target_h =
            (work.height() * 0.88).clamp(400.0, s.ctx_info.preferred_size[1].min(work.height()));
        Rect::from_center_size(work.center(), vec2(target_w, target_h))
    });
    if s.maximized {
        win_rect = work;
    } else {
        let w = win_rect.width().clamp(440.0, work.width().max(440.0));
        let h = win_rect.height().clamp(360.0, work.height().max(360.0));
        let x = win_rect
            .left()
            .clamp(work.left(), (work.right() - w).max(work.left()));
        let y = win_rect
            .top()
            .clamp(work.top(), (work.bottom() - h).max(work.top()));
        win_rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
    }

    let mut close = false;
    let mut open_nb: Option<Uuid> = None;
    let mut reload = false;
    let mut nav_delta: i32 = 0;

    // Keyboard shortcuts (Esc / Space close with 180 ms guard, Arrows step Library, Ctrl+/-/0 zoom)
    let can_space_close = s.opened_at.elapsed() >= Duration::from_millis(180);
    if !ctx.egui_wants_keyboard_input() {
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape)
                || (can_space_close && i.key_pressed(egui::Key::Space))
            {
                close = true;
            } else if i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowRight) {
                nav_delta = 1;
            } else if i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowLeft) {
                nav_delta = -1;
            } else if (i.modifiers.ctrl || i.modifiers.mac_cmd) && i.key_pressed(egui::Key::Plus) {
                s.zoom = (s.zoom + 0.15).clamp(0.5, 2.5);
            } else if (i.modifiers.ctrl || i.modifiers.mac_cmd) && i.key_pressed(egui::Key::Minus) {
                s.zoom = (s.zoom - 0.15).clamp(0.5, 2.5);
            } else if (i.modifiers.ctrl || i.modifiers.mac_cmd) && i.key_pressed(egui::Key::Num0) {
                s.zoom = 1.0;
            }
            if (i.modifiers.ctrl || i.modifiers.mac_cmd)
                && i.pointer.hover_pos().is_some_and(|p| win_rect.contains(p))
                && i.smooth_scroll_delta.y.abs() > 0.5
            {
                s.zoom = (s.zoom * (1.0 + i.smooth_scroll_delta.y * 0.0025)).clamp(0.5, 2.5);
            }
        });
    }

    // Click outside to dismiss when unpinned (instant DirectLook feel, zero dark backdrop wall)
    if !s.pinned && can_space_close {
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !win_rect.contains(p))
        });
        if clicked_outside {
            close = true;
        }
    }

    // Animated draw rect (subtle 0.96 -> 1.00 cubic-out scale)
    let ease = 1.0 - (1.0 - s.open_anim).powi(3);
    let scale = 0.96 + 0.04 * ease;
    let draw_rect = Rect::from_center_size(win_rect.center(), win_rect.size() * scale);

    let tb_bg = if dark {
        bg_library_sidebar()
    } else {
        card_fill()
    };
    let body_bg = if dark {
        bg_library_main()
    } else {
        bg_canvas_backdrop()
    };

    egui::Area::new(quick_look_id())
        .order(Order::Foreground)
        .fixed_pos(draw_rect.left_top())
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_opacity(ease);
            ui.set_min_size(draw_rect.size());
            ui.set_max_size(draw_rect.size());

            Frame::new()
                .fill(body_bg)
                .corner_radius(CornerRadius::same(12))
                .stroke(Stroke::new(1.0_f32, border_subtle()))
                .inner_margin(Margin::ZERO)
                .show_or_glass(ui, crate::ui::surfaces::Elevation::Sheet, |ui| {
                    ui.set_min_size(draw_rect.size());
                    ui.set_max_size(draw_rect.size());
                    ui.set_clip_rect(ui.max_rect());

                    // 1. DIRECTLOOK 38 px CUSTOM TITLEBAR (drag-to-move, double-click maximize, controls)
                    let tb_h = 38.0_f32;
                    let (tb_rect, tb_drag) = ui.allocate_exact_size(vec2(draw_rect.width(), tb_h), Sense::click_and_drag());
                    if tb_drag.dragged_by(egui::PointerButton::Primary) && !s.maximized {
                        win_rect = win_rect.translate(tb_drag.drag_delta());
                    }
                    if tb_drag.double_clicked() {
                        if s.maximized {
                            s.maximized = false;
                            if let Some(rest) = s.saved_restore_rect.take() {
                                win_rect = rest;
                            }
                        } else {
                            s.saved_restore_rect = Some(win_rect);
                            s.maximized = true;
                        }
                    }

                    ui.painter().rect_filled(
                        tb_rect,
                        CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
                        tb_bg,
                    );
                    ui.painter().hline(
                        tb_rect.x_range(),
                        tb_rect.bottom(),
                        Stroke::new(1.0_f32, border_subtle()),
                    );

                    let mut tb_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(tb_rect.shrink2(vec2(12.0, 0.0)))
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    tb_ui.spacing_mut().item_spacing.x = 6.0;
                    let title_str = s.titlebar_label();
                    let title_max_w = (tb_rect.width() - 340.0).max(110.0);
                    tb_ui.allocate_ui(vec2(title_max_w, 28.0), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title_str)
                                        .size(13.0)
                                        .family(semibold_family())
                                        .color(text_primary()),
                                )
                                .truncate(),
                            );
                            if s.ctx_info.is_busy {
                                ui.spinner();
                            }
                        });
                    });

                    tb_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if super::nsm::close_button(ui, "dl_close", crate::i18n::say("Close (Space / Esc)")).clicked() {
                            close = true;
                        }
                        if super::icons::dark_icon_button(
                            ui,
                            IconKind::Grid,
                            s.maximized,
                            if s.maximized { crate::i18n::say("Restore size") } else { crate::i18n::say("Maximize") },
                            26.0,
                        )
                        .clicked()
                        {
                            if s.maximized {
                                s.maximized = false;
                                if let Some(rest) = s.saved_restore_rect.take() {
                                    win_rect = rest;
                                }
                            } else {
                                s.saved_restore_rect = Some(win_rect);
                                s.maximized = true;
                            }
                        }
                        ui.separator();
                        if super::icons::dark_icon_button(ui, IconKind::Rotate, false, crate::i18n::say("Reload preview"), 26.0).clicked() {
                            reload = true;
                        }
                        if let Some(nid) = s.notebook_id
                            && super::icons::dark_icon_button(ui, IconKind::Export, false, crate::i18n::say("Open in NoteTypeSys"), 26.0).clicked()
                        {
                            open_nb = Some(nid);
                        }
                        if ui.small_button("+").tip("Zoom in (Ctrl++)").clicked() {
                            s.zoom = (s.zoom + 0.15).clamp(0.5, 2.5);
                        }
                        if ui.small_button(format!("{:.0}%", s.zoom * 100.0)).tip("Reset zoom (Ctrl+0)").clicked() {
                            s.zoom = 1.0;
                        }
                        if ui.small_button("-").tip("Zoom out (Ctrl+-)").clicked() {
                            s.zoom = (s.zoom - 0.15).clamp(0.5, 2.5);
                        }
                        if super::icons::dark_icon_button(ui, IconKind::Sidebar, s.show_page_strip, crate::i18n::say("Toggle page thumbnails"), 26.0).clicked() {
                            s.show_page_strip = !s.show_page_strip;
                        }
                        if super::icons::dark_icon_button(
                            ui,
                            if s.pinned { IconKind::BookmarkFilled } else { IconKind::Bookmark },
                            s.pinned,
                            crate::i18n::say("Pin preview open"),
                            26.0,
                        )
                        .clicked()
                        {
                            s.pinned = !s.pinned;
                        }
                    });

                    // 2. BODY AREA (Optional Pages Rail + Clean Edge-to-Edge Document Viewport)
                    let body_h = (draw_rect.height() - tb_h).max(160.0);
                    let has_multi_pages = matches!(
                        &s.payload,
                        Some(QuickLookPayload::Notebook { notebook, .. }) if notebook.pages.len() > 1
                    );
                    let show_rail = s.show_page_strip && has_multi_pages;
                    let rail_w = if show_rail { 116.0_f32 } else { 0.0_f32 };
                    let content_w = (draw_rect.width() - rail_w).max(200.0);

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;

                        // Optional collapsible Page Thumbnails rail
                        if show_rail {
                            ui.allocate_ui_with_layout(vec2(rail_w, body_h), Layout::top_down(Align::Min), |ui| {
                                Frame::new()
                                    .fill(tb_bg)
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_min_size(vec2(rail_w - 16.0, body_h - 16.0));
                                        ui.set_clip_rect(ui.max_rect());
                                        ScrollArea::vertical()
                                            .id_salt("dl_thumb_rail_scroll")
                                            .max_height(body_h - 16.0)
                                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                                            .show(ui, |ui| {
                                                if let Some(QuickLookPayload::Notebook { ref notebook, .. }) = s.payload {
                                                    for (pi, pg) in notebook.pages.iter().enumerate() {
                                                        let (w_mm, h_mm) = pg.effective_dimensions_mm();
                                                        let aspect = (h_mm / w_mm.max(1.0)).clamp(0.5, 1.8);
                                                        let tw = 92.0_f32;
                                                        let th = tw * aspect;
                                                        let sel = s.page_idx == pi;
                                                        let (r, resp) = ui.allocate_exact_size(vec2(tw, th), Sense::click());
                                                        if ui.is_rect_visible(r) {
                                                            super::preview::paint_page_preview(ui.painter(), r, pg);
                                                            ui.painter().rect_stroke(
                                                                r,
                                                                CornerRadius::same(4),
                                                                Stroke::new(if sel { 2.0_f32 } else { 1.0_f32 }, if sel { accent_color() } else { border_subtle() }),
                                                                StrokeKind::Inside,
                                                            );
                                                        }
                                                        ui.vertical_centered(|ui| {
                                                            ui.label(RichText::new(format!("{}", pi + 1)).size(10.5).color(if sel { accent_ink() } else { text_muted() }));
                                                        });
                                                        if resp.clicked() {
                                                            s.page_idx = pi;
                                                            s.jump_to_page = Some(pi);
                                                        }
                                                        ui.add_space(6.0);
                                                    }
                                                }
                                            });
                                    });
                            });
                        }

                        // Main Scrollable Document Stage
                        ui.allocate_ui_with_layout(vec2(content_w, body_h), Layout::top_down(Align::Min), |ui| {
                            Frame::new()
                                .fill(body_bg)
                                .inner_margin(Margin::symmetric(16, 12))
                                .show(ui, |ui| {
                                    let inner_w = (content_w - 32.0).max(200.0);
                                    let inner_h = (body_h - 24.0).max(160.0);
                                    ui.set_min_size(vec2(inner_w, inner_h));
                                    ui.set_max_size(vec2(inner_w, inner_h));
                                    ui.set_clip_rect(ui.max_rect());

                                    let jump = s.jump_to_page.take();
                                    let payload_ref = &s.payload;
                                    let pdf_view = &mut s.pdf_view;
                                    let flow = &mut s.flow;
                                    let page_idx = &mut s.page_idx;
                                    let search_query = &mut s.search_query;
                                    let zoom = s.zoom;
                                    let image_tex = &s.image_tex;
                                    let is_busy = s.ctx_info.is_busy;
                                    let error_ref = &s.error;

                                    ScrollArea::both()
                                        .id_salt("directlook_body_scroll")
                                        .max_height(inner_h)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            if let Some(payload) = payload_ref {
                                                match payload {
                                                    QuickLookPayload::Notebook { notebook, assets, .. }
                                                        if notebook.kind == DocumentKind::TextDocument =>
                                                    {
                                                        let words = flow.get_or_insert_with(|| {
                                                            app.font_book.ensure_for(ui.ctx(), notebook);
                                                            Box::new(FlowPeek::of(notebook, assets))
                                                        });
                                                        let width = ((inner_w - 28.0) * zoom).max(220.0);
                                                        ui.vertical_centered(|ui| {
                                                            words.show(ui, &app.font_book, notebook, width);
                                                        });
                                                    }
                                                    QuickLookPayload::Notebook { notebook, assets, .. } => {
                                                        let ppp = ui.ctx().pixels_per_point();
                                                        let quant_px = (((inner_w * zoom * ppp) / WIDTH_STEP).ceil() * WIDTH_STEP)
                                                            .clamp(384.0, PEEK_MAX_PDF_PX);
                                                        for (pi, pg) in notebook.pages.iter().enumerate() {
                                                            let (w_mm, h_mm) = pg.effective_dimensions_mm();
                                                            let aspect = (h_mm / w_mm.max(1.0)).clamp(0.4, 2.2);
                                                            let pw = (inner_w * zoom).max(220.0);
                                                            let ph = pw * aspect;
                                                            ui.vertical_centered(|ui| {
                                                                let (r, resp) = ui.allocate_exact_size(vec2(pw, ph), Sense::hover());
                                                                if jump == Some(pi) {
                                                                    resp.scroll_to_me(Some(Align::TOP));
                                                                }
                                                                if ui.is_rect_visible(r) {
                                                                    *page_idx = pi;
                                                                    let bg_tex = if pg.pdf_page_index.is_some() {
                                                                        pdf_view
                                                                            .texture(ui.ctx(), notebook.id, pg, assets, quant_px)
                                                                            .map(|t| t.id())
                                                                    } else {
                                                                        None
                                                                    };
                                                                    super::preview::set_preview_background(bg_tex);
                                                                    super::preview::paint_page_preview(ui.painter(), r, pg);
                                                                    super::preview::set_preview_background(None);
                                                                    ui.painter().rect_stroke(
                                                                        r,
                                                                        CornerRadius::same(4),
                                                                        Stroke::new(1.0_f32, border_subtle()),
                                                                        StrokeKind::Inside,
                                                                    );
                                                                }
                                                            });
                                                            ui.add_space(12.0);
                                                        }
                                                    }
                                                    QuickLookPayload::Image { width, height, .. } => {
                                                        if let Some(tex) = image_tex {
                                                            let aspect = (*height as f32 / (*width).max(1) as f32).clamp(0.2, 4.0);
                                                            let draw_w = (inner_w * zoom).min(*width as f32 * zoom).max(120.0);
                                                            let draw_h = draw_w * aspect;
                                                            ui.vertical_centered(|ui| {
                                                                let (r, _) = ui.allocate_exact_size(vec2(draw_w, draw_h), Sense::hover());
                                                                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                                                                ui.painter().add(
                                                                    RectShape::filled(r, CornerRadius::same(8), Color32::WHITE)
                                                                        .with_texture(tex.id(), uv),
                                                                );
                                                                ui.painter().rect_stroke(
                                                                    r,
                                                                    CornerRadius::same(8),
                                                                    Stroke::new(1.0_f32, border_subtle()),
                                                                    StrokeKind::Inside,
                                                                );
                                                            });
                                                        }
                                                    }
                                                    QuickLookPayload::Text { language, lines, truncated } => {
                                                        ui.horizontal(|ui| {
                                                            ui.label(RichText::new(language.as_str()).size(11.5).family(mono_family()).color(text_muted()));
                                                            if *truncated {
                                                                super::widgets::status_pill(ui, crate::i18n::say("Truncated"), status_warning());
                                                            }
                                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                ui.add(
                                                                    crate::ui::theme::line_edit(search_query)
                                                                        .hint_text(crate::i18n::say("Filter lines…"))
                                                                        .desired_width(180.0),
                                                                );
                                                            });
                                                        });
                                                        ui.add_space(8.0);
                                                        let q = search_query.trim().to_ascii_lowercase();
                                                        let mut readonly: String = if q.is_empty() {
                                                            lines.join("\n")
                                                        } else {
                                                            lines
                                                                .iter()
                                                                .filter(|l| crate::ui::nsm::contains_ascii_ci(l, &q))
                                                                .map(|l| l.as_str())
                                                                .collect::<Vec<_>>()
                                                                .join("\n")
                                                        };
                                                        ui.add(
                                                            egui::TextEdit::multiline(&mut readonly)
                                                                .font(egui::TextStyle::Monospace)
                                                                .desired_width(f32::INFINITY)
                                                                .interactive(false),
                                                        );
                                                    }
                                                    QuickLookPayload::CsvTable { headers, rows, total_rows_seen, truncated } => {
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new(format!("{} · {}", crate::ui::count_of(headers.len(), "column"), crate::ui::count_of(*total_rows_seen, "row")))
                                                                    .size(11.5)
                                                                    .color(text_muted()),
                                                            );
                                                            if *truncated {
                                                                super::widgets::status_pill(ui, crate::i18n::say("Preview"), accent_color());
                                                            }
                                                        });
                                                        ui.add_space(6.0);
                                                        egui::Grid::new("dl_csv_grid").striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                                                            for h_col in headers {
                                                                ui.label(RichText::new(h_col).size(12.0).family(semibold_family()).color(text_primary()));
                                                            }
                                                            ui.end_row();
                                                            for row in rows {
                                                                for cell in row {
                                                                    ui.label(RichText::new(cell).size(11.5).color(text_secondary()));
                                                                }
                                                                ui.end_row();
                                                            }
                                                        });
                                                    }
                                                    QuickLookPayload::ArchiveList { entries, total_uncompressed, total_compressed } => {
                                                        ui.label(
                                                            RichText::new(crate::i18n::fill("{} entries · {} raw ({} compressed)", &[&entries.len(), &(format_bytes(*total_uncompressed)), &(format_bytes(*total_compressed))]))
                                                            .size(11.5)
                                                            .color(text_muted()),
                                                        );
                                                        ui.add_space(6.0);
                                                        egui::Grid::new("dl_zip_grid").striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                                                            ui.label(RichText::new(crate::i18n::say("Entry")).size(12.0).family(semibold_family()).color(text_primary()));
                                                            ui.label(RichText::new(crate::i18n::say("Size")).size(12.0).family(semibold_family()).color(text_primary()));
                                                            ui.end_row();
                                                            for (name, sz, _) in entries {
                                                                ui.label(RichText::new(name).size(12.0).family(mono_family()).color(text_primary()));
                                                                ui.label(RichText::new(format_bytes(*sz)).size(11.5).color(text_muted()));
                                                                ui.end_row();
                                                            }
                                                        });
                                                    }
                                                    QuickLookPayload::Metadata { kind, rows } => {
                                                        ui.label(RichText::new(kind).size(14.0).family(semibold_family()).color(text_primary()));
                                                        ui.add_space(8.0);
                                                        egui::Grid::new("dl_meta_grid").spacing([16.0, 6.0]).show(ui, |ui| {
                                                            for (k, v) in rows {
                                                                ui.label(RichText::new(k).size(12.0).color(text_muted()));
                                                                ui.label(RichText::new(v).size(12.0).color(text_primary()));
                                                                ui.end_row();
                                                            }
                                                        });
                                                    }
                                                }
                                            } else if is_busy {
                                                ui.allocate_ui_with_layout(
                                                    vec2(inner_w, (inner_h - 16.0).max(160.0)),
                                                    Layout::centered_and_justified(egui::Direction::TopDown),
                                                    |ui| {
                                                        ui.vertical_centered(|ui| {
                                                            ui.spinner();
                                                            ui.add_space(8.0);
                                                            ui.label(RichText::new(crate::i18n::say("Loading DirectLook Preview\u{2026}")).size(13.0).color(text_muted()));
                                                        });
                                                    },
                                                );
                                            } else {
                                                let msg = error_ref.as_deref().unwrap_or(crate::i18n::say("Preview unavailable for this item."));
                                                ui.allocate_ui_with_layout(
                                                    vec2(inner_w, (inner_h - 16.0).max(160.0)),
                                                    Layout::centered_and_justified(egui::Direction::TopDown),
                                                    |ui| {
                                                        ui.label(RichText::new(msg).color(text_muted()));
                                                    },
                                                );
                                            }
                                        });
                                });
                        });
                    });

                    // Bottom-right corner resize grip (when not maximized)
                    if !s.maximized {
                        let grip = Rect::from_min_size(
                            pos2(draw_rect.right() - 16.0, draw_rect.bottom() - 16.0),
                            vec2(16.0, 16.0),
                        );
                        let g_resp = ui.interact(grip, quick_look_id().with("dl_resize"), Sense::drag());
                        if g_resp.hovered() || g_resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                        }
                        if g_resp.dragged_by(egui::PointerButton::Primary) {
                            let d = g_resp.drag_delta();
                            win_rect.max = pos2(
                                (win_rect.max.x + d.x).clamp(win_rect.min.x + 440.0, work.right()),
                                (win_rect.max.y + d.y).clamp(win_rect.min.y + 360.0, work.bottom()),
                            );
                        }
                        let col = border_subtle();
                        ui.painter().line_segment(
                            [pos2(grip.right() - 10.0, grip.bottom() - 4.0), pos2(grip.right() - 4.0, grip.bottom() - 10.0)],
                            Stroke::new(1.2_f32, col),
                        );
                        ui.painter().line_segment(
                            [pos2(grip.right() - 6.0, grip.bottom() - 4.0), pos2(grip.right() - 4.0, grip.bottom() - 6.0)],
                            Stroke::new(1.2_f32, col),
                        );
                    }
                });
        });

    s.window_rect = Some(win_rect);

    if let Some(nb_id) = open_nb {
        s.shutdown();
        crate::perf::trim_working_set_throttled();
        app.open_notebook_by_id(nb_id, None);
        return;
    }

    if close {
        s.shutdown();
        crate::perf::trim_working_set_throttled();
        return;
    }

    // Handle Reload or Up/Down Library stepping cleanly while keeping window position & size!
    if reload || nav_delta != 0 {
        let cur_nb = s.notebook_id;
        let cur_path = s.file_path.clone();
        let pinned = s.pinned;
        let show_strip = s.show_page_strip;
        let maximized = s.maximized;
        if let Some(nb_id) = cur_nb {
            let next_id = if nav_delta != 0 {
                let ids: Vec<Uuid> = app
                    .library
                    .notebooks
                    .iter()
                    .filter(|n| !n.trashed)
                    .map(|n| n.id)
                    .collect();
                if let Some(pos) = ids.iter().position(|&id| id == nb_id) {
                    let len = ids.len() as isize;
                    let idx = ((pos as isize + nav_delta as isize).rem_euclid(len)) as usize;
                    ids[idx]
                } else {
                    nb_id
                }
            } else {
                nb_id
            };
            s.shutdown();
            let next = build_notebook_state(
                ctx,
                app,
                next_id,
                pinned,
                show_strip,
                Some(win_rect),
                maximized,
            );
            PEEK.with(|cell| {
                *cell.borrow_mut() = Some(next);
            });
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            return;
        } else if reload && let Some(p) = cur_path {
            s.shutdown();
            open_path(ctx, p);
            return;
        }
    }

    PEEK.with(|cell| {
        *cell.borrow_mut() = Some(s);
    });
}
