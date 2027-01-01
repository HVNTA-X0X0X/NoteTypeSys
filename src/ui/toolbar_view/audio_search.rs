//! Audio recording/playback bar, transcript drawer, STT bar, accessories menu, and in-doc search.

use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::spoken::Tip as _;
use crate::ui::state::ActiveTool;
use crate::ui::state::NoteSysApp;
use crate::ui::state::RightDrawer;
use crate::ui::theme::*;
use egui::Margin;
use egui::Pos2;
use egui::Rect;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Ui;
use egui::Vec2;
use uuid::Uuid;

pub(crate) fn toggle_audio_recording(app: &mut NoteSysApp) {
    if app.audio.is_recording() {
        app.finish_recording();
    } else {
        match app.audio.start_recording() {
            Ok(_) => {
                app.recording_doc = app.active_doc().map(|d| d.notebook.id);
                app.notify("Recording audio in this notebook");
            }
            Err(e) => app.notify(e),
        }
    }
}

pub(super) fn show_audio_bar_if_active(ui: &mut egui::Ui, app: &mut NoteSysApp) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    show_accessories_menu(ctx, app);
    let is_rec = app.audio.is_recording();
    let playing_id = app.audio.playing_clip_id();
    if !is_rec && playing_id.is_none() {
        return;
    }
    let peaks_buf = if !is_rec && playing_id.is_some() {
        Some(app.audio.waveform_peaks(48))
    } else {
        None
    };
    let playback_tuple = peaks_buf.as_deref().map(|p| {
        (
            p,
            app.audio.playback_position_ms(),
            app.audio.playback_duration_ms().max(1),
            app.audio.is_playing(),
            app.audio.playback_speed(),
        )
    });
    let acts = crate::ui::motion_components::show_lecture_voice_bar(
        ctx,
        is_rec,
        app.audio.current_recording_ms(),
        app.audio.live_rms(),
        playback_tuple,
    );
    if acts.toggle_record {
        toggle_audio_recording(app);
    }
    if acts.toggle_play {
        app.audio.toggle_pause();
    }
    if let Some(ms) = acts.seek_ms {
        app.audio.seek_ms(ms);
    }
    if acts.cycle_speed {
        let spd = app.audio.playback_speed();
        let next = match (spd * 100.0).round() as u32 {
            ..=80 => 1.0,
            81..=110 => 1.25,
            111..=135 => 1.5,
            136..=175 => 2.0,
            _ => 0.75,
        };
        app.audio.set_playback_speed(next);
    }
    let bookmark_position = app.audio.playback_position_ms();
    if acts.add_bookmark
        && let Some(cid) = app.audio.playing_clip_id()
        && let Some(doc) = app.active_doc_mut()
        && let Some(clip) = doc.notebook.audio_clips.iter_mut().find(|c| c.id == cid)
    {
        let pos = bookmark_position;
        let idx = clip.bookmarks.len() + 1;
        clip.bookmarks.push(crate::model::document::AudioBookmark {
            id: Uuid::new_v4(),
            label: crate::i18n::fill(
                "Mark {idx} ({}s)",
                &[&idx, &format_args!("{:.1}", pos as f32 / 1000.0)],
            ),
            offset_ms: pos,
        });
        doc.notebook.touch();
        doc.dirty = true;
        app.notify(crate::i18n::fill(
            "Saved lecture bookmark at {}s",
            &[&format_args!("{:.1}", pos as f32 / 1000.0)],
        ));
    }
    if acts.stop_playback {
        app.audio.stop_playback();
    }
}

/// Accessories menu under the microphone button: record, recordings, zoom window, ruler.
pub(super) fn show_accessories_menu(ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::ui::widgets::{Trail, group, menu_item};
    let id = egui::Id::unique("accessories_menu_open");
    if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let anchor: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::unique("accessories_anchor")))
        .unwrap_or(egui::Rect::from_min_size(
            Pos2::new(300.0, 60.0),
            Vec2::splat(28.0),
        ));
    let mut close = false;
    let area = egui::Area::new(egui::Id::unique("accessories_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(anchor.center().x - 20.0, anchor.bottom() + 8.0))
        .constrain_to(ctx.content_rect().shrink(8.0))
        .show(ctx, |ui| {
            // Fit below the button that opened the menu, so it never covers the window controls.
            let max_h = (ctx.content_rect().bottom() - anchor.bottom() - 72.0).max(200.0);
            crate::ui::surfaces::frame(
                ui,
                16,
                crate::ui::surfaces::Elevation::Popover,
                Margin::same(12),
                |ui| {
                    ui.set_width(276.0);
                    crate::ui::dir::mirror(ui);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::say("Accessories"))
                                .strong()
                                .size(crate::ui::theme::FONT_ROW)
                                .color(text_primary()),
                        );
                    });
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("accessories_scroll")
                        .max_height(max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            group(ui, "", "", |ui| {
                                if menu_item(
                                    ui,
                                    true,
                                    Some(IconKind::Record),
                                    "Record Audio",
                                    None,
                                    Trail::None,
                                )
                                .clicked()
                                {
                                    toggle_audio_recording(app);
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Play),
                                    "Show Recordings",
                                    None,
                                    Trail::None,
                                )
                                .clicked()
                                {
                                    app.split_ui.right_drawer = RightDrawer::Audio;
                                    close = true;
                                }
                                let stt_active = app.stt.is_active();
                                if menu_item(
                                    ui,
                                    false,
                                    Some(if stt_active {
                                        IconKind::Stop
                                    } else {
                                        IconKind::Mic
                                    }),
                                    if stt_active {
                                        crate::i18n::say("Stop Dictation")
                                    } else {
                                        crate::i18n::say("Dictate")
                                    },
                                    Some(if stt_active {
                                        "Esc"
                                    } else {
                                        crate::i18n::say("Speech to Text · Ctrl+Shift+M")
                                    }),
                                    Trail::None,
                                )
                                .clicked()
                                {
                                    app.toggle_dictation();
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Translate),
                                    "Translate\u{2026}",
                                    Some(crate::i18n::say("Ctrl+Shift+T")),
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.open_translate(None);
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::ZoomBox),
                                    "Zoom Window",
                                    None,
                                    Trail::Check(app.zoom_window.open),
                                )
                                .clicked()
                                {
                                    app.zoom_window.open = !app.zoom_window.open;
                                    if let Some(doc) = app.active_doc() {
                                        app.zoom_window.page_index = doc.active_page;
                                    }
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Ruler),
                                    "Ruler",
                                    None,
                                    Trail::Check(app.ruler.visible),
                                )
                                .clicked()
                                {
                                    app.ruler.visible = !app.ruler.visible;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Ruler),
                                    "Protractor",
                                    None,
                                    Trail::Check(app.protractor.visible),
                                )
                                .clicked()
                                {
                                    app.protractor.visible = !app.protractor.visible;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Ruler),
                                    "Measure",
                                    None,
                                    Trail::Check(app.tools.active_tool == ActiveTool::Measure),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::Measure;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Grid),
                                    "Snap grid",
                                    None,
                                    Trail::Check(app.snap.show_grid),
                                )
                                .clicked()
                                {
                                    app.snap.show_grid = !app.snap.show_grid;
                                    app.snap.snap_to_grid = app.snap.show_grid;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::ReadOnly),
                                    "Redact area",
                                    None,
                                    Trail::Check(app.tools.active_tool == ActiveTool::Redact),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::Redact;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Page),
                                    "Document builder\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.doc_builder.open = true;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Gear),
                                    "PDF tools\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.pdf_ops.open = true;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Grid),
                                    "Paper templates\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.custom_tpl.open = true;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Gear),
                                    "Customize toolbar",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.overlays_ui.toolbar_customize_open = true;
                                    close = true;
                                }
                            });
                            ui.add_space(6.0);
                            group(ui, "More tools", "", |ui| {
                                if menu_item(
                                    ui,
                                    true,
                                    Some(IconKind::Flashcards),
                                    "Study this notebook",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    crate::ui::study_tools::open(app);
                                    close = true;
                                }
                                let due = crate::ui::study_view::due_count(app);
                                let label =
                                    (due > 0).then(|| crate::i18n::fill("{due} due", &[&due]));
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Flashcards),
                                    "Review cards",
                                    label.as_deref(),
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    crate::ui::study_view::review_due(app);
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Import),
                                    "Save a web page\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    crate::ui::web_clip::open(app, None);
                                    close = true;
                                }
                                use crate::ui::studios as po;
                                let studio_items: &[(
                                    IconKind,
                                    &str,
                                    Option<&str>,
                                    fn(&egui::Context),
                                )] = &[
                                    (
                                        IconKind::Pen,
                                        crate::i18n::say("Scratchpad"),
                                        Some("N"),
                                        po::toggle_scratchpad,
                                    ),
                                    (
                                        IconKind::Sparkles,
                                        crate::i18n::say("Graphs and algebra"),
                                        None,
                                        po::open_grapher_cas,
                                    ),
                                    (
                                        IconKind::Lightbulb,
                                        crate::i18n::say("Chemistry, units and solids"),
                                        None,
                                        po::open_stem_lab_sheet,
                                    ),
                                    (
                                        IconKind::GraphNetwork,
                                        crate::i18n::say("Diagram from text"),
                                        None,
                                        po::open_mermaid_studio_sheet,
                                    ),
                                    (
                                        IconKind::Search,
                                        crate::i18n::say("Search by meaning"),
                                        None,
                                        po::open_semantic_search_sheet,
                                    ),
                                    (
                                        IconKind::Grid,
                                        crate::i18n::say("Calculation cells"),
                                        None,
                                        po::open_reactive_cells_sheet,
                                    ),
                                    (
                                        IconKind::MusicNote,
                                        crate::i18n::say("Notation and metronome"),
                                        None,
                                        po::open_music_synth_sheet,
                                    ),
                                    (
                                        IconKind::Bookmark,
                                        crate::i18n::say("Citations"),
                                        None,
                                        po::open_bibtex_sheet,
                                    ),
                                    (
                                        IconKind::Image,
                                        crate::i18n::say("Read from the screen"),
                                        Some(crate::i18n::say("Ctrl+Alt+S")),
                                        po::open_global_snip_sheet,
                                    ),
                                    (
                                        IconKind::Copy,
                                        crate::i18n::say("Combine, compress or sign PDF files"),
                                        None,
                                        crate::ui::pdf_files::open,
                                    ),
                                    (
                                        IconKind::Page,
                                        crate::i18n::say("PDF forms and passwords"),
                                        None,
                                        po::open_pdf_tools_sheet,
                                    ),
                                    (
                                        IconKind::List,
                                        crate::i18n::say("PDF outline"),
                                        None,
                                        po::open_outline_editor_sheet,
                                    ),
                                    (
                                        IconKind::Bookmark,
                                        crate::i18n::say("EPUB book"),
                                        None,
                                        po::open_epub_reader_sheet,
                                    ),
                                    (
                                        IconKind::Mic,
                                        crate::i18n::say("Edit recording"),
                                        None,
                                        crate::ui::recording_edit::open,
                                    ),
                                    (
                                        IconKind::Clock,
                                        crate::i18n::say("Macros"),
                                        None,
                                        crate::ui::macros::open,
                                    ),
                                    (
                                        IconKind::Gear,
                                        crate::i18n::say("Links and hotkeys"),
                                        None,
                                        po::open_win_shell_sheet,
                                    ),
                                ];
                                for &(ic, lbl, hint, open_fn) in studio_items.iter() {
                                    if menu_item(ui, false, Some(ic), lbl, hint, Trail::Chevron)
                                        .clicked()
                                    {
                                        open_fn(ctx);
                                        close = true;
                                    }
                                }
                                let doc = app.open_docs.get(app.active_tab);
                                if doc.is_some_and(|d| d.notebook.is_pdf_document)
                                    && menu_item(
                                        ui,
                                        false,
                                        Some(IconKind::TextBox),
                                        crate::i18n::say("Edit a PDF as text\u{2026}"),
                                        None,
                                        Trail::Chevron,
                                    )
                                    .clicked()
                                {
                                    crate::ui::pdf_as_text::from_open_notebook();
                                    close = true;
                                }
                            });
                            ui.add_space(4.0);
                            group(ui, "", "", |ui| {
                                if menu_item(
                                    ui,
                                    true,
                                    Some(IconKind::TextBox),
                                    "Select text",
                                    None,
                                    Trail::Check(app.tools.active_tool == ActiveTool::TextSelect),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::TextSelect;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Pen),
                                    "Eyedropper",
                                    None,
                                    Trail::Check(app.tools.active_tool == ActiveTool::Eyedropper),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::Eyedropper;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Duplicate),
                                    "Format Painter",
                                    None,
                                    Trail::Check(
                                        app.tools.active_tool == ActiveTool::FormatPainter,
                                    ),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::FormatPainter;
                                    app.shape_style.format_painter = None;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Image),
                                    "Snip: copy text or picture",
                                    None,
                                    Trail::Check(app.tools.active_tool == ActiveTool::Snapshot),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::Snapshot;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Bookmark),
                                    "Insert Hyperlink",
                                    None,
                                    Trail::Check(app.tools.active_tool == ActiveTool::Hyperlink),
                                )
                                .clicked()
                                {
                                    app.tools.active_tool = ActiveTool::Hyperlink;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Grid),
                                    "LaTeX equation\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.media_modals.editing_latex_image = None;
                                    app.media_modals.latex_open = true;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Molecule),
                                    "Molecule\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    crate::ui::molecule::open(app);
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::FountainNib),
                                    "Signatures\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.signatures_ui.open = true;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Image),
                                    "From webcam\u{2026}",
                                    None,
                                    Trail::Chevron,
                                )
                                .clicked()
                                {
                                    app.media_modals.webcam_open = true;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::List),
                                    "Markups list",
                                    None,
                                    Trail::None,
                                )
                                .clicked()
                                {
                                    app.split_ui.sidebar_open = true;
                                    app.split_ui.sidebar_tab =
                                        crate::ui::state::SidebarTab::Markups;
                                    close = true;
                                }
                                if menu_item(
                                    ui,
                                    false,
                                    Some(IconKind::Grid),
                                    "Layers",
                                    None,
                                    Trail::None,
                                )
                                .clicked()
                                {
                                    app.split_ui.sidebar_open = true;
                                    app.split_ui.sidebar_tab = crate::ui::state::SidebarTab::Layers;
                                    close = true;
                                }
                            });
                        });
                },
            );
        });
    crate::ui::motion::pop_layer(
        ctx,
        area.response.layer_id,
        egui::Id::unique("accessories_pop"),
        Pos2::new(anchor.center().x, anchor.bottom() + 8.0),
        0.94,
    );
    let on_opener = ctx
        .pointer_interact_pos()
        .is_some_and(|p| anchor.contains(p));
    let away = crate::ui::motion::pressed_outside(ctx, &area.response) && !on_opener;
    if close || away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

/// Audio drawer: every recording of the notebook with play, rename-free label and delete.
pub(crate) fn show_audio_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::ui::widgets::{Trail, group, menu_item};

    let has_clips = app
        .active_doc()
        .is_some_and(|d| !d.notebook.audio_clips.is_empty());
    if !has_clips {
        let text = crate::i18n::say(
            "Write while it records. Tap a stroke later, and you hear what was said at that moment.",
        );
        if crate::ui::empty::show(
            ui,
            IconKind::Mic,
            crate::i18n::say("No recordings yet"),
            text,
            Some(crate::i18n::say("Start recording")),
        ) {
            toggle_audio_recording(app);
        }
        return;
    }
    let clips = app
        .active_doc()
        .map(|d| d.notebook.audio_clips.clone())
        .unwrap_or_default();
    let mut delete: Option<uuid::Uuid> = None;
    let mut import = None;
    let selected_id = ui.make_persistent_id("audio_transcript_selected_clip");
    // The newest recording is open unless another one was picked.
    let mut selected: Option<uuid::Uuid> = ui
        .data(|data| data.get_temp(selected_id))
        .filter(|id| clips.iter().any(|c| c.id == *id))
        .or_else(|| clips.last().map(|c| c.id));
    group(ui, "", "", |ui| {
        for (i, clip) in clips.iter().enumerate() {
            let playing_this = app.audio.playing_clip_id() == Some(clip.id);
            let total_s = clip.duration_ms / 1000;
            let sub = if total_s >= 60 {
                format!("{}:{:02}", total_s / 60, total_s % 60)
            } else {
                format!("{total_s}s")
            };
            let r = menu_item(
                ui,
                i == 0,
                Some(if playing_this && app.audio.is_playing() {
                    IconKind::Pause
                } else {
                    IconKind::Play
                }),
                &clip.label,
                Some(&sub),
                Trail::None,
            );
            if r.clicked() {
                selected = Some(clip.id);
                if playing_this {
                    app.audio.toggle_pause();
                } else if let Some(bytes) = app.active_doc_mut().and_then(|d| d.sound_of(clip.id))
                    && let Err(e) = app.audio.play_wav_bytes(clip.id, &bytes, 0)
                {
                    app.notify(e);
                }
            }
            crate::ui::widgets::clean_context_menu(&r, ("audio_clip_ctx", clip.id), |ui| {
                if crate::ui::widgets::cmd_row(ui, IconKind::TextBox, "Open transcript", false)
                    .clicked()
                {
                    selected = Some(clip.id);
                    ui.close();
                }
                if crate::ui::widgets::cmd_row(ui, IconKind::Pen, "Edit recording…", false)
                    .clicked()
                {
                    crate::ui::recording_edit::open_clip(ui.ctx(), clip.id);
                    ui.close();
                }
                if crate::ui::widgets::cmd_row(
                    ui,
                    IconKind::Link,
                    "Copy link to this moment",
                    false,
                )
                .clicked()
                {
                    let ms = if playing_this {
                        app.audio.playback_position_ms()
                    } else {
                        0
                    };
                    if let Some(d) = app.active_doc() {
                        let page = crate::engine::win_shell::build_page_uri(
                            d.notebook.id,
                            d.active_page + 1,
                        );
                        let (m, s) = (ms / 60_000, ms / 1000 % 60);
                        let label = clip.label.replace(['[', ']'], " ");
                        let link = format!("[{label} {m}:{s:02}]({page}?clip={}&t={ms})", clip.id);
                        ui.ctx().copy_text(link);
                    }
                    app.notify("Link copied. Paste it into a page of Knowledge");
                    ui.close();
                }
                if crate::ui::widgets::cmd_row(ui, IconKind::Import, "Attach SRT or WebVTT", false)
                    .clicked()
                {
                    import = Some(clip.id);
                    ui.close();
                }
                if crate::ui::widgets::cmd_row(ui, IconKind::Trash, "Delete recording", true)
                    .clicked()
                {
                    delete = Some(clip.id);
                    ui.close();
                }
            });
        }
    });
    if let Some(clip) = import {
        selected = Some(clip);
        import_audio_transcript(app, clip);
    }
    if !clips.is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new(crate::i18n::say(
                "Right-click a recording to edit or delete it.",
            ))
            .size(11.0)
            .color(text_muted()),
        );
    }
    if let Some(id) = delete {
        if app.audio.playing_clip_id() == Some(id) {
            app.audio.stop_playback();
        }
        if let Some(doc) = app.active_doc_mut() {
            let asset = doc
                .notebook
                .audio_clips
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.asset_name.clone());
            doc.notebook.audio_clips.retain(|c| c.id != id);
            if let Some(a) = asset {
                doc.assets.files.remove(&a);
            }
            doc.assets
                .files
                .remove(&crate::engine::transcript::asset_name(id));
            for p in &mut doc.notebook.pages {
                for st in &mut p.strokes {
                    if st.audio_clip_id == Some(id) {
                        st.audio_clip_id = None;
                    }
                }
            }
            doc.notebook.touch();
            doc.dirty = true;
        }
        if selected == Some(id) {
            selected = None;
        }
    }
    if let Some(clip) = selected.and_then(|id| {
        clips
            .iter()
            .find(|clip| clip.id == id && Some(id) != delete)
    }) {
        show_audio_transcript(ui, app, clip);
    }
    if let Some(id) = selected {
        ui.data_mut(|data| data.insert_temp(selected_id, id));
    }
}

pub(super) fn import_audio_transcript(app: &mut NoteSysApp, clip: uuid::Uuid) {
    use std::io::Read;

    let Some(path) = rfd::FileDialog::new()
        .add_filter(crate::i18n::say("Caption files"), &["srt", "vtt"])
        .pick_file()
    else {
        return;
    };
    let load = || -> Result<Vec<u8>, String> {
        let mut text = String::new();
        std::fs::File::open(path)
            .map_err(|error| error.to_string())?
            .take(crate::engine::transcript::MAX_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|error| error.to_string())?;
        let cues = crate::engine::transcript::parse(&text)?;
        serde_json::to_vec(&cues).map_err(|error| error.to_string())
    };
    match load() {
        Ok(bytes) => {
            if let Some(doc) = app.active_doc_mut()
                && doc
                    .notebook
                    .audio_clips
                    .iter()
                    .any(|candidate| candidate.id == clip)
            {
                doc.assets
                    .files
                    .insert(crate::engine::transcript::asset_name(clip), bytes);
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        Err(error) => app.notify(crate::i18n::fill(
            "Could not attach captions: {error}",
            &[&error],
        )),
    }
}

pub(super) fn show_audio_transcript(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    clip: &crate::model::document::AudioClip,
) {
    use crate::engine::transcript::{Cue, active_cue, asset_name};
    use std::sync::Arc;

    let Some(doc) = app.active_doc_mut() else {
        return;
    };
    let id = ui.make_persistent_id((doc.notebook.id, clip.id, "synced_transcript"));
    let name = asset_name(clip.id);
    let bytes = doc.assets.files.materialize_lazy(&name);
    ui.add_space(8.0);
    ui.label(RichText::new(crate::i18n::say("Transcript")).strong());
    if let Some(share) = app.reading_share(clip.id) {
        ui.horizontal(|ui| {
            crate::ui::widgets::progress_ring(ui, share, 22.0, accent_color());
            ui.label(crate::i18n::fill(
                "Writing it down, {} %",
                &[&format_args!("{:.0}", share * 100.0)],
            ));
            if crate::ui::widgets::action_button(ui, None, crate::i18n::say("Stop"), false)
                .clicked()
            {
                app.stop_reading(clip.id);
            }
        });
        return;
    }
    let Some(bytes) = bytes else {
        ui.horizontal(|ui| {
            use crate::ui::widgets::action_button;
            if action_button(
                ui,
                Some(IconKind::TextBox),
                crate::i18n::say("Write it down"),
                true,
            )
            .clicked()
            {
                app.write_down_clip(clip.id, ui.ctx());
            }
            if action_button(
                ui,
                Some(IconKind::Import),
                crate::i18n::say("Attach captions"),
                false,
            )
            .tip("An SRT or WebVTT file")
            .clicked()
            {
                import_audio_transcript(app, clip.id);
            }
        });
        return;
    };
    type Cache = (Arc<Vec<u8>>, Arc<Vec<Cue>>);
    let cached = ui.data(|data| data.get_temp::<Cache>(id.with("cues")));
    let cues = if let Some((_, cues)) = cached.filter(|(source, _)| Arc::ptr_eq(source, &bytes)) {
        cues
    } else {
        if bytes.len() as u64 > crate::engine::transcript::MAX_BYTES * 4 {
            ui.label(crate::i18n::say(
                "The saved caption file is too large to preview.",
            ));
            return;
        }
        let parsed = serde_json::from_slice::<Vec<Cue>>(bytes.as_slice());
        let Ok(parsed) = parsed else {
            ui.label(crate::i18n::say(
                "The saved caption file could not be read.",
            ));
            return;
        };
        let cues = Arc::new(parsed);
        ui.data_mut(|data| data.insert_temp(id.with("cues"), (bytes, Arc::clone(&cues))));
        cues
    };
    let current = (app.audio.playing_clip_id() == Some(clip.id))
        .then(|| active_cue(&cues, app.audio.playback_position_ms()))
        .flatten();
    if app.audio.playing_clip_id() == Some(clip.id) && app.audio.is_playing() {
        crate::perf::request_repaint_after(std::time::Duration::from_millis(50));
    }
    let mut follow = ui
        .data(|data| data.get_temp::<bool>(id.with("follow")))
        .unwrap_or(true);
    let mut follow_changed = false;
    ui.horizontal(|ui| {
        follow_changed = crate::ui::nsm::switch(ui, &mut follow)
            .tip("Follow the active caption")
            .changed();
        ui.label(crate::i18n::say("Follow playback"));
    });
    speaker_names(ui, app, clip.id, &cues);
    let previous = ui.data(|data| data.get_temp::<usize>(id.with("last_cue")));
    let mut scroll = egui::ScrollArea::vertical().max_height(256.0).id_salt(id);
    let row_h = 52.0;
    let stride = row_h + ui.spacing().item_spacing.y;
    let jumped = follow && current.is_some() && (follow_changed || current != previous);
    if jumped && let Some(index) = current {
        scroll = scroll.vertical_scroll_offset(index.saturating_sub(1) as f32 * stride);
    }
    let mut seek_to = None;
    if let Some(cue) = current.and_then(|index| cues.get(index))
        && !cue.segments.is_empty()
    {
        let position = app.audio.playback_position_ms();
        let active = cue
            .segments
            .partition_point(|word| word.start_ms <= position)
            .saturating_sub(1);
        ui.horizontal_wrapped(|ui| {
            for (index, word) in cue.segments.iter().enumerate() {
                let variant = if index == active {
                    crate::ui::nsm::ButtonVariant::Primary
                } else {
                    crate::ui::nsm::ButtonVariant::Ghost
                };
                if crate::ui::nsm::button(
                    ui,
                    (id, "timed_caption", index),
                    None,
                    &word.text,
                    variant,
                    24.0,
                )
                .clicked()
                {
                    seek_to = Some(word.start_ms.min(clip.duration_ms.saturating_sub(1)));
                }
            }
        });
    }
    let output = scroll.show_rows(ui, row_h, cues.len(), |ui, range| {
        for index in range {
            let cue = &cues[index];
            let seconds = cue.start_ms / 1000;
            let timestamp = format!("{:02}:{:02}", seconds / 60, seconds % 60);
            let color = if current == Some(index) {
                accent_ink()
            } else {
                text_primary()
            };
            let part = |color| {
                egui::text::TextFormat::simple(egui::TextStyle::Button.resolve(ui.style()), color)
            };
            let mut label = egui::text::LayoutJob::default();
            label.append(&timestamp, 0.0, part(text_muted()));
            if let Some(who) = &cue.speaker {
                label.append(&format!("{who}:"), 8.0, part(accent_color()));
            }
            label.append(&cue.text, 8.0, part(color));
            if ui
                .add_sized(
                    [ui.available_width(), row_h],
                    egui::Button::new(label).selected(current == Some(index)),
                )
                .tip(&cue.text)
                .clicked()
            {
                seek_to = Some(cue.start_ms.min(clip.duration_ms.saturating_sub(1)));
            }
        }
    });
    let last_offset = ui.data(|data| data.get_temp::<f32>(id.with("scroll_offset")));
    if follow
        && !jumped
        && !follow_changed
        && ui.rect_contains_pointer(output.inner_rect)
        && last_offset.is_some_and(|offset| (offset - output.state.clamped_offset().y).abs() > 0.5)
    {
        follow = false;
    }
    ui.data_mut(|data| {
        data.insert_temp(id.with("follow"), follow);
        data.insert_temp(id.with("scroll_offset"), output.state.clamped_offset().y);
        if let Some(index) = current {
            data.insert_temp(id.with("last_cue"), index);
        } else {
            data.remove::<usize>(id.with("last_cue"));
        }
    });
    if let Some(position) = seek_to {
        if app.audio.playing_clip_id() == Some(clip.id) {
            app.audio.seek_ms(position);
        } else if let Some(bytes) = app
            .active_doc_mut()
            .and_then(|doc| doc.assets.files.materialize_lazy(&clip.asset_name))
            && let Err(error) = app.audio.play_wav_bytes(clip.id, &bytes, position)
        {
            app.notify(error);
        }
    }
}

/// The people in a transcript. A click on a name changes it everywhere.
fn speaker_names(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    clip: uuid::Uuid,
    cues: &[crate::engine::transcript::Cue],
) {
    use crate::engine::recording;
    let mut names: Vec<&str> = Vec::new();
    for who in cues.iter().filter_map(|c| c.speaker.as_deref()) {
        if !names.contains(&who) {
            names.push(who);
        }
    }
    if names.is_empty() {
        return;
    }
    let mut change = None;
    ui.horizontal_wrapped(|ui| {
        for who in names {
            let chip = crate::ui::widgets::tool_chip(ui, who, false).tip("Rename");
            let id = ui.scope_id().with((clip, who, "speaker"));
            if chip.clicked() {
                ui.data_mut(|d| d.insert_temp(id, who.to_owned()));
            }
            egui::Popup::menu(&chip)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    let mut name = ui
                        .data(|d| d.get_temp::<String>(id))
                        .unwrap_or_else(|| who.to_owned());
                    let field = ui.add(
                        crate::ui::theme::line_edit(&mut name)
                            .hint_text(crate::i18n::say("Name"))
                            .desired_width(180.0),
                    );
                    if chip.clicked() {
                        field.request_focus();
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.data_mut(|d| d.insert_temp(id, name.clone()));
                    let done = crate::ui::widgets::action_button(
                        ui,
                        None,
                        crate::i18n::say("Rename"),
                        true,
                    );
                    if (done.clicked() || enter) && !name.trim().is_empty() {
                        change = Some((who.to_owned(), name));
                        ui.close();
                    }
                });
        }
    });
    if let Some((old, new)) = change
        && let Some(doc) = app.active_doc_mut()
    {
        let mut cues = cues.to_vec();
        recording::rename_speaker(&mut cues, &old, &new);
        if recording::set_cues(&mut doc.assets.files, clip, &cues).is_ok() {
            doc.notebook.touch();
            doc.dirty = true;
        }
    }
}

pub(super) fn show_in_doc_search_bar(ctx: &egui::Context, app: &mut NoteSysApp) {
    let open = app.active_doc().map(|d| d.doc_search_open).unwrap_or(false);
    if !open {
        return;
    }
    // GoodNotes-style Search panel: a floating card at the left with Notes / Outlines tabs.
    let avail = ctx.content_rect();
    let screen = ctx.content_rect();
    let max_h = (screen.bottom() - avail.top() - 16.0).clamp(240.0, 620.0);
    let mut close = false;
    let mut jump: Option<usize> = None;
    // On the side of its button. 360 is its width with the margins.
    let left = if crate::i18n::is_rtl() {
        screen.right() - 368.0
    } else {
        8.0
    };
    let area = egui::Area::new(egui::Id::unique("doc_search_panel"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(left, avail.top() + 6.0))
        .constrain_to(screen.shrink(8.0))
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                16,
                crate::ui::surfaces::Elevation::Popover,
                Margin::same(12),
                |ui| {
                    ui.set_width(336.0);
                    ui.set_max_height(max_h - 24.0);
                    crate::ui::dir::mirror(ui);
                    let tab_id = egui::Id::unique("doc_search_tab");
                    let mut tab: u8 = ui.data(|d| d.get_temp(tab_id)).unwrap_or(0);
                    let Some(doc) = app.active_doc_mut() else {
                        return;
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 30.0;
                        egui::Frame::new()
                            .fill(fill_soft())
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    paint_icon(ui.painter(), r, IconKind::Search, text_secondary());
                                    let te = ui.add(
                                        crate::ui::theme::line_edit(&mut doc.doc_search_query)
                                            .hint_text(crate::i18n::say("Search"))
                                            .desired_width(164.0)
                                            .frame(egui::Frame::NONE),
                                    );
                                    if ui
                                        .data_mut(|d| {
                                            d.remove_temp::<bool>(egui::Id::unique(
                                                "focus_doc_search",
                                            ))
                                        })
                                        .unwrap_or(false)
                                    {
                                        te.request_focus();
                                    }
                                    let te_enter = te.has_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    doc.refresh_search_debounced(ui.ctx(), te_enter);
                                    let hit_count = doc.doc_search_hits.len();
                                    if hit_count > 0 {
                                        let cur = doc.doc_search_idx.min(hit_count - 1);
                                        ui.label(
                                            RichText::new(format!("{}/{}", cur + 1, hit_count))
                                                .size(11.0)
                                                .color(text_secondary()),
                                        );
                                        let shift = ui.input(|i| i.modifiers.shift);
                                        if te.has_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        {
                                            if shift {
                                                doc.prev_search_hit();
                                            } else {
                                                doc.next_search_hit();
                                            }
                                            jump = doc
                                                .doc_search_hits
                                                .get(doc.doc_search_idx)
                                                .map(|h| h.page_index);
                                        }
                                    }
                                });
                            });
                        if !doc.doc_search_hits.is_empty() {
                            if crate::ui::icons::dark_icon_button(
                                ui,
                                IconKind::ChevronLeft,
                                false,
                                crate::i18n::say("Previous match (Shift+Enter)"),
                                26.0,
                            )
                            .clicked()
                            {
                                doc.prev_search_hit();
                                jump = doc
                                    .doc_search_hits
                                    .get(doc.doc_search_idx)
                                    .map(|h| h.page_index);
                            }
                            if crate::ui::icons::dark_icon_button(
                                ui,
                                IconKind::ChevronRight,
                                false,
                                crate::i18n::say("Next match (Enter)"),
                                26.0,
                            )
                            .clicked()
                            {
                                doc.next_search_hit();
                                jump = doc
                                    .doc_search_hits
                                    .get(doc.doc_search_idx)
                                    .map(|h| h.page_index);
                            }
                        }
                        if crate::ui::icons::dark_icon_button(
                            ui,
                            IconKind::Close,
                            false,
                            crate::i18n::say("Close search"),
                            28.0,
                        )
                        .clicked()
                        {
                            close = true;
                        }
                    });
                    ui.add_space(6.0);
                    crate::ui::widgets::segmented(
                        ui,
                        &mut tab,
                        &[(0u8, crate::i18n::say("Notes")), (1u8, "Outlines")],
                    );
                    ui.data_mut(|d| d.insert_temp(tab_id, tab));
                    ui.add_space(8.0);
                    let q = doc.doc_search_query.trim().to_lowercase();
                    if q.is_empty() {
                        let text = crate::i18n::say(
                            "Handwriting, typed notes, PDF text and outline titles.",
                        );
                        crate::ui::empty::show(
                            ui,
                            IconKind::Search,
                            crate::i18n::say("Find anything in here"),
                            text,
                            None,
                        );
                        return;
                    }
                    if tab == 1 {
                        fn walk(
                            items: &[crate::model::document::OutlineItem],
                            q: &str,
                            out: &mut Vec<(String, usize)>,
                        ) {
                            for it in items {
                                if crate::ui::nsm::contains_ascii_ci(&it.title, q) {
                                    out.push((it.title.clone(), it.page_index));
                                }
                                walk(&it.children, q, out);
                            }
                        }
                        let mut hits = Vec::new();
                        walk(&doc.notebook.outline, &q, &mut hits);
                        if hits.is_empty() {
                            crate::ui::empty::show(
                                ui,
                                IconKind::List,
                                crate::i18n::say("No outline title fits"),
                                "",
                                None,
                            );
                        }
                        for (title, page) in hits {
                            if crate::ui::widgets::menu_item(
                                ui,
                                false,
                                Some(IconKind::List),
                                &title,
                                Some(&crate::i18n::fill("Page {}", &[&(page + 1)])),
                                crate::ui::widgets::Trail::None,
                            )
                            .clicked()
                            {
                                jump = Some(page);
                            }
                        }
                        return;
                    }
                    // Typo-tolerant, ranked: best-matching pages first (cached by query + revision).
                    if doc.doc_panel_search_key.0 != q
                        || doc.doc_panel_search_key.1 != doc.notebook.revision
                    {
                        let mut scored: Vec<(usize, i32, String)> = doc
                            .notebook
                            .pages
                            .iter()
                            .enumerate()
                            .filter_map(|(i, p)| {
                                let text = p.searchable_text();
                                let m = crate::engine::fuzzy::fuzzy_match(&q, &text)?;
                                let pos = case_insensitive_ranges(&text, &q)
                                    .first()
                                    .map_or(0, |&(s, _)| s);
                                let start = text
                                    .char_indices()
                                    .map(|(b, _)| b)
                                    .find(|b| *b + 30 >= pos)
                                    .unwrap_or(0);
                                let snippet: String = text[start..]
                                    .chars()
                                    .take(70)
                                    .collect::<String>()
                                    .replace('\n', " ");
                                Some((i, m.score, snippet))
                            })
                            .collect();
                        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                        doc.doc_panel_search_key = (q, doc.notebook.revision);
                        doc.doc_panel_search_hits = scored;
                    }
                    let hit_n = doc.doc_panel_search_hits.len();
                    let hit_lbl = if hit_n == 1 {
                        crate::i18n::say("1 page matched").to_string()
                    } else {
                        crate::i18n::fill("{} matched", &[&(crate::ui::count_of(hit_n, "page"))])
                    };
                    ui.label(RichText::new(hit_lbl).size(11.5).color(accent_ink()));
                    ui.add_space(4.0);
                    ScrollArea::vertical()
                        .max_height(max_h - 160.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let row_w = ui.available_width().max(180.0);
                            for (i, _, snippet) in doc.doc_panel_search_hits.iter().take(40) {
                                let page = &doc.notebook.pages[*i];
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 64.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(rect, 8.0, toolbar_hover());
                                }
                                let th = Rect::from_min_size(
                                    Pos2::new(rect.left() + 4.0, rect.top() + 8.0),
                                    Vec2::new(34.0, 48.0),
                                );
                                crate::ui::sidebar_view::paint_mini_page_preview(
                                    ui.painter(),
                                    th,
                                    page,
                                );
                                let text_left = rect.left() + 46.0;
                                let text_w = (rect.right() - text_left - 8.0).max(60.0);
                                ui.painter().text(
                                    Pos2::new(text_left, rect.top() + 14.0),
                                    egui::Align2::LEFT_CENTER,
                                    crate::i18n::fill("Page {}", &[&(i + 1)]),
                                    egui::FontId::new(12.5, crate::ui::theme::semibold_family()),
                                    text_primary(),
                                );
                                let mut job = egui::text::LayoutJob {
                                    wrap: egui::text::TextWrapping {
                                        max_width: text_w,
                                        max_rows: 2,
                                        break_anywhere: true,
                                        overflow_character: Some('\u{2026}'),
                                    },
                                    ..Default::default()
                                };
                                let q_norm = doc.doc_search_query.trim().to_lowercase();
                                let font_id = egui::FontId::proportional(11.0);
                                if !q_norm.is_empty() {
                                    let mut cursor = 0usize;
                                    for (m_start, m_end) in
                                        case_insensitive_ranges(snippet, &q_norm)
                                    {
                                        if m_start < cursor {
                                            continue;
                                        }
                                        if m_start > cursor {
                                            job.append(
                                                &snippet[cursor..m_start],
                                                0.0,
                                                egui::TextFormat::simple(
                                                    font_id.clone(),
                                                    text_muted(),
                                                ),
                                            );
                                        }
                                        job.append(
                                            &snippet[m_start..m_end],
                                            0.0,
                                            egui::TextFormat {
                                                font_id: egui::FontId::new(
                                                    11.0,
                                                    crate::ui::theme::semibold_family(),
                                                ),
                                                color: accent_color(),
                                                background: accent_color().gamma_multiply(0.18),
                                                ..Default::default()
                                            },
                                        );
                                        cursor = m_end;
                                    }
                                    if cursor < snippet.len() {
                                        job.append(
                                            &snippet[cursor..],
                                            0.0,
                                            egui::TextFormat::simple(font_id.clone(), text_muted()),
                                        );
                                    }
                                } else {
                                    job.append(
                                        snippet.as_str(),
                                        0.0,
                                        egui::TextFormat::simple(font_id, text_muted()),
                                    );
                                }
                                let galley = ui.painter().layout_job(job);
                                let text_clip = Rect::from_min_max(
                                    Pos2::new(text_left, rect.top() + 24.0),
                                    Pos2::new(rect.right() - 6.0, rect.bottom() - 4.0),
                                );
                                ui.painter().with_clip_rect(text_clip).galley(
                                    Pos2::new(text_left, rect.top() + 25.0),
                                    galley,
                                    text_muted(),
                                );
                                if resp.clicked() {
                                    jump = Some(*i);
                                    // The first match on that page becomes the active (orange) one.
                                    if let Some(h) =
                                        doc.doc_search_hits.iter().position(|h| h.page_index == *i)
                                    {
                                        doc.doc_search_idx = h;
                                    }
                                }
                            }
                        });
                },
            );
        });
    crate::ui::motion::pop_layer(
        ctx,
        area.response.layer_id,
        egui::Id::unique("doc_search_pop"),
        Pos2::new(176.0, avail.top() + 6.0),
        0.94,
    );
    if let Some(doc) = app.active_doc_mut() {
        if let Some(p) = jump {
            doc.go_to_page(p);
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            doc.doc_search_open = false;
        }
    }
}

fn case_insensitive_ranges(haystack: &str, needle_lower: &str) -> Vec<(usize, usize)> {
    if needle_lower.is_empty() {
        return Vec::new();
    }
    let mut low = String::with_capacity(haystack.len());
    let mut map: Vec<(usize, usize)> = Vec::with_capacity(haystack.len() + 1);
    for (orig_b, ch) in haystack.char_indices() {
        let low_b = low.len();
        for lc in ch.to_lowercase() {
            low.push(lc);
        }
        map.push((low_b, orig_b));
    }
    map.push((low.len(), haystack.len()));
    let mut out = Vec::new();
    for (idx, _) in low.match_indices(needle_lower) {
        let s_pos = map.partition_point(|&(lb, _)| lb <= idx).saturating_sub(1);
        let e_target = idx + needle_lower.len();
        let e_pos = map
            .partition_point(|&(lb, _)| lb < e_target)
            .min(map.len() - 1);
        let orig_s = map[s_pos].1;
        let orig_e = map[e_pos].1.max(orig_s);
        out.push((orig_s, orig_e));
    }
    out
}
