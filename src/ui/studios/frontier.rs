//! Frontier Studios (Hybrid Semantic Search, Reactive Cells/.ipynb, Music Synth/Metronome, PDF Sign, EPUB Reader, Windows Shell URI).

use egui::{Id, Key, RichText};
use uuid::Uuid;

use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;

// ============================================================================
// FRONTIER STUDIOS (Semantic Search, Reactive Cells/.ipynb, Music Synth/Metronome,
// PDF Digital Signatures, Native EPUB Reader, Windows Shell URI)
// ============================================================================

use crate::engine::everywhere;

const ID_SEMANTIC_SEARCH: &str = "power_semantic_search_sheet";
const ID_REACTIVE_CELLS: &str = "power_reactive_cells_sheet";
const ID_MUSIC_SYNTH: &str = "power_music_synth_sheet";
const ID_EPUB_READER: &str = "power_epub_reader_sheet";
const ID_WIN_SHELL: &str = "power_win_shell_sheet";

#[derive(Clone, Default)]
struct SemanticSearchState {
    open: bool,
    query: String,
    hits: Vec<everywhere::Found>,
    asked: bool,
}

#[derive(Clone, Default)]
struct ReactiveUiState {
    open: bool,
    sheet: crate::engine::reactive_cells::ReactiveSheet,
    status: String,
}

#[derive(Clone)]
struct MusicSynthState {
    open: bool,
    score: String,
    bpm: f32,
    beats_per_bar: u32,
    tap_times: Vec<f64>,
    status: String,
}

impl Default for MusicSynthState {
    fn default() -> Self {
        Self {
            open: false,
            score: "C4+E4+G4 F4+A4+C5 G4+B4+D5 C5".to_owned(),
            bpm: 112.0,
            beats_per_bar: 4,
            tap_times: Vec::new(),
            status: String::new(),
        }
    }
}

#[derive(Clone, Default)]
struct EpubUiState {
    open: bool,
    book: Option<crate::engine::epub_reader::EpubBook>,
    chapter_idx: usize,
    status: String,
}

pub fn open_reactive_cells_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<ReactiveUiState>(Id::unique(ID_REACTIVE_CELLS))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_REACTIVE_CELLS), st);
    });
}
pub fn open_music_synth_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<MusicSynthState>(Id::unique(ID_MUSIC_SYNTH))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_MUSIC_SYNTH), st);
    });
}
pub fn open_semantic_search_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<SemanticSearchState>(Id::unique(ID_SEMANTIC_SEARCH))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_SEMANTIC_SEARCH), st);
    });
}
pub fn open_epub_reader_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<EpubUiState>(Id::unique(ID_EPUB_READER))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_EPUB_READER), st);
    });
}
pub fn open_win_shell_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(ID_WIN_SHELL), true));
}

pub(super) fn show_frontier_studios(ctx: &egui::Context, app: &mut NoteSysApp) {
    show_semantic_search_sheet(ctx, app);
    show_reactive_cells_sheet(ctx, app);
    show_music_synth_sheet(ctx, app);
    show_epub_reader_sheet(ctx, app);
    show_win_shell_sheet(ctx, app);
}

fn show_semantic_search_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_SEMANTIC_SEARCH);
    let Some(mut st) = ctx.data(|d| d.get_temp::<SemanticSearchState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut run_search = false;
    let mut jump_target: Option<everywhere::Place> = None;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "hybrid_semantic_search_sheet",
        "Search by meaning",
        "Close",
        580.0,
        460.0,
        |ui| {
            ui.horizontal(|ui| {
                let te = ui.add(
                    crate::ui::theme::line_edit(&mut st.query)
                        .desired_width(380.0)
                        .hint_text(crate::i18n::say(
                            "Search by meaning (e.g. energy conservation, matrix eigenvalues)…",
                        )),
                );
                if (te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    || crate::ui::widgets::tool_chip(ui, "Search", true).clicked()
                {
                    run_search = true;
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if st.hits.is_empty() {
                    let text = if st.asked {
                        crate::i18n::say("Nothing goes with that.")
                    } else {
                        crate::i18n::say("Looks through all notebooks and pages, by topic as well as by word.")
                    };
                    ui.label(RichText::new(text).color(text_muted()));
                }
                for hit in &st.hits {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&hit.name)
                            .family(semibold_family())
                            .size(12.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::ui::widgets::tool_chip(ui, "Open", false).clicked() {
                                jump_target = Some(hit.place);
                            }
                        });
                    });
                    if !hit.text.is_empty() {
                        ui.label(RichText::new(&hit.text).size(11.0).color(text_secondary()));
                    }
                    ui.separator();
                }
            });
        },
    );
    if run_search {
        thread_local! {
            static NOTES: std::cell::RefCell<everywhere::Meaning> = std::cell::RefCell::default();
        }
        st.hits = NOTES.with(|n| {
            let mut n = n.borrow_mut();
            n.renew(&app.library, &app.knowledge_space);
            n.search(&st.query, 20)
        });
        st.asked = true;
    }
    if let Some(place) = jump_target {
        crate::ui::command_palette::go(ctx, app, place);
        st.open = false;
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_reactive_cells_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_REACTIVE_CELLS);
    let Some(mut st) = ctx.data(|d| d.get_temp::<ReactiveUiState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut dirty = false;
    let mut export_ipynb = false;
    let mut import_ipynb = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "reactive_cells_ipynb_sheet",
        "Calculation cells",
        "Close",
        600.0,
        480.0,
        |ui| {
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "+ Add Cell", true).clicked() {
                    st.sheet
                        .cells
                        .push(crate::engine::reactive_cells::ReactiveCell::new(
                            "y", "v * 2", "",
                        ));
                    dirty = true;
                }
                if crate::ui::widgets::tool_chip(ui, "Export .ipynb…", false).clicked() {
                    export_ipynb = true;
                }
                if crate::ui::widgets::tool_chip(ui, "Import .ipynb…", false).clicked() {
                    import_ipynb = true;
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(310.0)
                .show(ui, |ui| {
                    let mut remove_idx: Option<usize> = None;
                    for (i, cell) in st.sheet.cells.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    crate::ui::theme::line_edit(&mut cell.name)
                                        .desired_width(52.0)
                                        .hint_text("var"),
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                            ui.label("=");
                            if ui
                                .add(
                                    crate::ui::theme::line_edit(&mut cell.expression)
                                        .desired_width(200.0),
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                            if let Some(v) = cell.value {
                                ui.label(
                                    RichText::new(format!("→ {v:.4}"))
                                        .family(semibold_family())
                                        .color(accent_ink()),
                                );
                            } else if let Some(ref e) = cell.error {
                                ui.label(RichText::new(e).size(11.0).color(ACCENT_DANGER));
                            }
                            if ui.small_button("×").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(ri) = remove_idx {
                        st.sheet.cells.remove(ri);
                        dirty = true;
                    }
                });
            if !st.status.is_empty() {
                ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
            }
        },
    );
    if dirty {
        st.sheet.recompute();
    }
    if export_ipynb
        && let Some(dest) = rfd::FileDialog::new()
            .add_filter(crate::i18n::say("Jupyter Notebook"), &["ipynb"])
            .set_file_name("notesys_cells.ipynb")
            .save_file()
    {
        match st.sheet.export_ipynb().and_then(|j| {
            crate::engine::atomic_save::write_atomic_checked(&dest, j.as_bytes(), None).map(|_| ())
        }) {
            Ok(()) => {
                st.status = crate::i18n::fill("Exported .ipynb to {}", &[&dest.display()]);
                app.notify(st.status.clone());
            }
            Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
        }
    }
    if import_ipynb
        && let Some(src) = rfd::FileDialog::new()
            .add_filter(crate::i18n::say("Jupyter Notebook"), &["ipynb"])
            .pick_file()
        && let Ok(raw) = std::fs::read_to_string(&src)
    {
        match crate::engine::reactive_cells::ReactiveSheet::import_ipynb(&raw) {
            Ok(loaded) => {
                st.sheet = loaded;
                st.status = crate::i18n::fill(
                    "Imported {} reactive cells from .ipynb",
                    &[&st.sheet.cells.len()],
                );
            }
            Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
        }
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_music_synth_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_MUSIC_SYNTH);
    let Some(mut st) = ctx.data(|d| d.get_temp::<MusicSynthState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut play_score = false;
    let mut play_metronome = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "music_synth_metronome_sheet",
        "Notation and metronome",
        "Close",
        520.0,
        360.0,
        |ui| {
            crate::ui::widgets::section_label(ui, "Polyphonic Piano Notation Synth");
            ui.add(
                crate::ui::theme::line_edit(&mut st.score)
                    .desired_width(ui.available_width())
                    .hint_text("e.g. C4+E4+G4 F4+A4+C5 G4 C5"),
            );
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut st.bpm, 40.0..=240.0).text(crate::i18n::say("BPM")));
                if crate::ui::widgets::tool_chip(ui, "Tap Tempo", false).clicked() {
                    let now = ctx.input(|i| i.time);
                    st.tap_times.push(now);
                    if st.tap_times.len() > 6 {
                        st.tap_times.remove(0);
                    }
                    if st.tap_times.len() >= 2 {
                        let span = st.tap_times[st.tap_times.len() - 1] - st.tap_times[0];
                        if span > 0.15 {
                            let avg_s = span / (st.tap_times.len() - 1) as f64;
                            st.bpm = (60.0 / avg_s as f32).clamp(40.0, 240.0);
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Time Sig:"));
                ui.add(
                    egui::DragValue::new(&mut st.beats_per_bar)
                        .range(2..=12)
                        .suffix("/4"),
                );
                if crate::ui::widgets::tool_chip(ui, "Play Notation", true).clicked() {
                    play_score = true;
                }
                if crate::ui::widgets::tool_chip(ui, "Play Metronome (4 bars)", false).clicked() {
                    play_metronome = true;
                }
            });
            if !st.status.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
            }
        },
    );
    if play_score {
        match crate::engine::music_synth::synthesize_sequence_wav(&st.score, st.bpm) {
            Ok(wav) => match app.audio.play_wav_bytes(Uuid::new_v4(), &wav, 0) {
                Ok(()) => {
                    st.status = crate::i18n::fill(
                        "Playing score at {} BPM",
                        &[&format_args!("{:.0}", st.bpm)],
                    )
                }
                Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
            },
            Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
        }
    }
    if play_metronome {
        match crate::engine::music_synth::synthesize_metronome_wav(st.bpm, st.beats_per_bar, 4) {
            Ok(wav) => match app.audio.play_wav_bytes(Uuid::new_v4(), &wav, 0) {
                Ok(()) => {
                    st.status = crate::i18n::fill(
                        "Metronome {}/4 @ {} BPM",
                        &[&st.beats_per_bar, &format_args!("{:.0}", st.bpm)],
                    )
                }
                Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
            },
            Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
        }
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_epub_reader_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_EPUB_READER);
    let Some(mut st) = ctx.data(|d| d.get_temp::<EpubUiState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut pick_epub = false;
    let mut convert_nb = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "native_epub_reader_sheet",
        "EPUB book",
        "Close",
        620.0,
        520.0,
        |ui| {
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "Open .epub…", true).clicked() {
                    pick_epub = true;
                }
                if st.book.is_some()
                    && crate::ui::widgets::tool_chip(ui, "Convert to Annotatable Notebook", false)
                        .clicked()
                {
                    convert_nb = true;
                }
            });
            ui.add_space(6.0);
            if let Some(ref book) = st.book {
                ui.label(
                    RichText::new(crate::i18n::fill(
                        "{} — {} ({} chapters)",
                        &[&book.title, &book.author, &book.chapters.len()],
                    ))
                    .family(semibold_family()),
                );
                ui.horizontal_wrapped(|ui| {
                    for (ci, ch) in book.chapters.iter().enumerate().take(12) {
                        if crate::ui::widgets::tool_chip(ui, &ch.title, ci == st.chapter_idx)
                            .clicked()
                        {
                            st.chapter_idx = ci;
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(310.0)
                    .show(ui, |ui| {
                        if let Some(ch) = book.chapters.get(st.chapter_idx) {
                            for para in &ch.paragraphs {
                                ui.label(RichText::new(para).size(13.0));
                                ui.add_space(4.0);
                            }
                        }
                    });
            } else {
                ui.label(RichText::new(crate::i18n::say("Open any DRM-free .epub textbook to read or convert with wide ink margins.")).color(text_muted()));
            }
            if !st.status.is_empty() {
                ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
            }
        },
    );
    if pick_epub
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("EPUB eBook", &["epub"])
            .pick_file()
    {
        match crate::engine::epub_reader::load_epub_file(&path) {
            Ok(book) => {
                st.chapter_idx = 0;
                st.status = crate::i18n::fill(
                    "Loaded `{}` ({} chapters)",
                    &[&book.title, &book.chapters.len()],
                );
                st.book = Some(book);
            }
            Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
        }
    }
    if convert_nb && let Some(ref book) = st.book {
        let nb = crate::engine::epub_reader::epub_to_notebook(book);
        app.create_and_open_notebook(nb, Default::default());
        st.open = false;
        app.notify("Imported EPUB textbook into annotatable notebook with wide margins");
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_win_shell_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_WIN_SHELL);
    if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let cur_uri = app
        .active_doc()
        .map(|d| crate::engine::win_shell::build_page_uri(d.notebook.id, d.active_page + 1))
        .unwrap_or_else(|| "notesys://quicknote".to_owned());

    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "windows_shell_uri_sheet",
        "Links and hotkeys",
        "Close",
        520.0,
        360.0,
        |ui| {
            crate::ui::widgets::section_label(ui, "Link to this page");
            ui.label(RichText::new(&cur_uri).size(12.0).color(accent_ink()));
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "Copy link", true).clicked() {
                    ui.ctx().copy_text(cur_uri.clone());
                    app.notify("Link copied");
                }
                if crate::ui::widgets::tool_chip(ui, "Open links and notes with this app", false)
                    .clicked()
                {
                    match crate::engine::win_shell::register_windows_uri_and_file_assoc() {
                        Ok(()) => app.notify("Links and notebooks now open with this app"),
                        Err(e) => {
                            app.notify(crate::i18n::fill("Windows did not allow it: {e}", &[&e]))
                        }
                    }
                }
            });
            ui.add_space(8.0);
            crate::ui::widgets::section_label(ui, "Hotkeys that work in any app");
            ui.label(RichText::new(crate::i18n::say("Ctrl+Alt+N: write a quick note")).size(12.0));
            ui.label(
                RichText::new(crate::i18n::say(
                    "Ctrl+Alt+S: read text or maths from the screen",
                ))
                .size(12.0),
            );
            ui.add_space(6.0);
            if crate::ui::widgets::tool_chip(ui, "Copy Jump-List Shortcuts Script", false).clicked()
            {
                ui.ctx()
                    .copy_text(crate::engine::win_shell::generate_jump_list_script());
                app.notify("Copied Windows Jump-List shortcut commands");
            }
        },
    );
    if out.done || out.cancel {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}
