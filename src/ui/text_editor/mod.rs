//! Modular Word-style rich text editor for "Text Document" notebooks.
//!
//! - [`session`]: font catalog, `FontBook`, `EditorSession`, undo/redo snapshots, and galley caching
//! - [`ribbon`]: Word ribbon toolbar, inspector text panel, swatches, and find & replace bar
//! - [`page_view`]: WYSIWYG paginated canvas layout and direct rich-text editing

mod keys;
mod marked;
mod page_view;
mod parts;
mod ribbon;
mod ribbon_art;
mod session;

pub(in crate::ui) use ribbon::swatches;
pub use session::{EditorSession, FontBook};

use crate::engine::intelligence::generate_flashcards_from_notebook;
use crate::engine::intelligence::local_summarize;
use crate::engine::richtext::*;
use crate::engine::wordcraft::DocViewMode;
use crate::model::library::FlashcardDeck;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use egui::Align;
use egui::Color32;
use egui::Frame;
use egui::Key;
use egui::Margin;
use egui::Modifiers;
use egui::RichText;
use egui::Ui;
use page_view::page;
use ribbon::find_bar;
use ribbon::ribbon;
use std::collections::BTreeSet;

/// Where a finished podcast job leaves its message for the UI thread.
fn podcast_msg_id() -> egui::Id {
    egui::Id::unique("text_podcast_msg")
}

#[derive(Clone)]
pub(super) enum Act {
    Toggle(u8),
    /// Bits of `CharStyle::fx` to change, and what they become.
    Effect(u16, u16),
    /// One of the reader's own styles, by its place.
    OwnStyle(usize),
    /// Keeps how the paragraph looks under this name.
    KeepStyle(String),
    /// Keeps the chosen paragraphs under this name, for every document.
    KeepPart(String),
    PutPart(usize),
    /// In half points.
    Size(u16),
    SizeDelta(i8),
    Font(u16),
    Color(u32),
    Highlight(u32),
    ClearFormat,
    Preset(ParaStyle),
    Bullet,
    Number,
    Check,
    Indent,
    Outdent,
    HangingIndent,
    Align(u8),
    /// Between the lines of the marked paragraphs.
    Spacing(f32),
    /// The same for all text without its own.
    DocSpacing(f32),
    ResetParagraph,
    ResetLetters,
    NextCase,
    ShowMarks,
    Link,
    Drawer(crate::engine::wordcraft::WordDrawer),
    Paper(u8),
    Undo,
    Redo,
    Cut,
    Copy,
    Find,
    Replace,
    Insert(String),
    LetterSpacing(i8),
    ChangeCase(u8),
    Save,
    Export(&'static str),
    Summarize(usize),
    Cards,
    Dictate,
    SortAlpha(bool),
    FormatPainter,
    ApplyAutoFormat,
    TranslateDoc,
    InsertGridTable(usize, usize),
    /// The chosen lines become a table.
    TextToTable,
    InsertImage,
    InsertEquation,
    InsertChart,
    InsertFormControl(u8),
    PrintDoc,
    /// Reads the document with the system voice, or stops if it is speaking.
    ReadAloud,
    /// Save the document as a spoken study podcast.
    Podcast,
    /// Opens this document in a second window.
    NewWindow,
    /// Document-wide font and size for text without its own.
    DefaultFont(u16),
    DefaultSize(u8),
    PastePlain,
    DropCap,
    InsertSmartArt,
    InsertWordArt,
    InsertFloat(crate::engine::wordcraft::FloatShape),
    DeleteCrossSel,
}

pub(super) use crate::engine::styles::{ParaStyle, counts, reading_time_label};

/// Pictures that can be put into a text document.
pub const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"];

/// Its name, the file, and how many of its dots make one of 96 to the inch.
type Brought = Vec<(String, Vec<u8>, f32)>;

fn picture_name(path: &std::path::Path) -> String {
    let name = path.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A picture was dropped on the open text document. It is put in with the next frame.
pub fn bring_picture(ctx: &egui::Context, path: &std::path::Path, bytes: Vec<u8>) {
    bring_sharp(ctx, picture_name(path), bytes, 1.0);
}

/// The same for a picture that has `dots` times as many dots as it needs on a screen.
pub fn bring_sharp(ctx: &egui::Context, name: String, bytes: Vec<u8>, dots: f32) {
    let one = (name, bytes, dots);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Brought>(egui::Id::unique("brought_pictures"))
            .push(one);
    });
    ctx.request_repaint();
}

/// The pictures that are waiting: dropped ones, and those in the clipboard after Ctrl+V.
fn brought(ctx: &egui::Context, here: bool) -> Brought {
    let id = egui::Id::unique("brought_pictures");
    let mut all: Brought = ctx.data_mut(|d| d.remove_temp(id)).unwrap_or_default();
    let (picture, text) = ctx.input(|i| {
        let picture = i.events.iter().find_map(|e| match e {
            egui::Event::PasteImage(p) => Some(p.clone()),
            _ => None,
        });
        let text = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
        (picture, text)
    });
    if !here || text {
        return all;
    }
    if let Some(p) = picture {
        let pixels: Vec<u8> = p
            .pixels()
            .iter()
            .flat_map(|c| c.to_srgba_unmultiplied())
            .collect();
        let mut png = std::io::Cursor::new(Vec::new());
        let size = (p.resolution()[0] as u32, p.resolution()[1] as u32);
        let done = image::RgbaImage::from_raw(size.0, size.1, pixels)
            .map(|i| i.write_to(&mut png, image::ImageFormat::Png));
        if matches!(done, Some(Ok(()))) {
            all.push((String::new(), png.into_inner(), 1.0));
        }
    }
    all
}

/// Puts a picture below the paragraph with the cursor. False if it is none.
fn insert_picture(
    app: &mut NoteSysApp,
    sess: &mut EditorSession,
    tab: usize,
    (name, bytes, dots): (&str, Vec<u8>, f32),
) -> bool {
    // Word knows PNG and JPEG. Everything else becomes PNG.
    let (bytes, ext) = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Jpeg) => (bytes, "jpg"),
        Ok(image::ImageFormat::Png) => (bytes, "png"),
        _ => {
            let mut png = std::io::Cursor::new(Vec::new());
            let done = image::load_from_memory(&bytes)
                .and_then(|p| p.write_to(&mut png, image::ImageFormat::Png));
            if done.is_err() {
                return false;
            }
            (png.into_inner(), "png")
        }
    };
    let size = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format();
    let Some((wide, _)) = size.ok().and_then(|r| r.into_dimensions().ok()) else {
        return false;
    };
    let Some(doc) = app.open_docs.get_mut(tab) else {
        return false;
    };
    doc.notebook
        .word_data
        .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
    sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
    let id = doc.notebook.word_data.alloc_id();
    let key = format!("word_img_{id}.{ext}");
    doc.assets.files.insert(key.clone(), bytes);
    let caption = match name {
        "" => String::new(),
        _ => {
            let blocks = doc.notebook.word_data.blocks.iter();
            let image = |b: &&_| matches!(b, crate::engine::wordcraft::DocBlock::Image { .. });
            let n = 1 + blocks.filter(image).count();
            crate::i18n::fill("Figure {id}: {name}", &[&n, &name])
        }
    };
    sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
        sess.wc.active_block_idx,
        crate::engine::wordcraft::DocBlock::Image {
            id,
            asset_key: key,
            // As large as at 96 dots an inch on a 16 cm column, but never wider than that.
            width_pct: (wide as f32 / dots / 605.0).clamp(0.1, 1.0),
            align: 1,
            wrap: crate::engine::wordcraft::ImageWrap::Inline,
            side_note: String::new(),
            caption,
        },
    );
    let (text, attrs) = doc.notebook.word_data.flatten_blocks_with_attrs();
    doc.notebook.flow_text = text;
    sess.attrs = attrs;
    sess.attrs_dirty = true;
    doc.notebook.touch();
    doc.dirty = true;
    true
}

pub(super) const PALETTE: [[u8; 3]; 20] = [
    [0, 0, 0],
    [68, 68, 68],
    [136, 136, 136],
    [204, 204, 204],
    [255, 255, 255],
    [192, 0, 0],
    [255, 0, 0],
    [255, 140, 0],
    [255, 192, 0],
    [255, 235, 59],
    [0, 150, 70],
    [0, 200, 120],
    [0, 176, 240],
    [0, 112, 192],
    [0, 51, 153],
    [112, 48, 160],
    [200, 60, 180],
    [233, 30, 99],
    [121, 85, 72],
    [96, 125, 139],
];

#[inline]
pub(super) fn rgb_c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub(crate) fn paper_colors(paper: u8) -> (Color32, Color32) {
    match paper {
        1 => (
            Color32::from_rgb(250, 244, 228),
            Color32::from_rgb(42, 36, 28),
        ),
        2 => (
            Color32::from_rgb(30, 33, 42),
            Color32::from_rgb(226, 230, 238),
        ),
        _ => (Color32::WHITE, Color32::from_rgb(28, 30, 36)),
    }
}

// ------------------------------------------------------------------------------------------
// Entry point
// ------------------------------------------------------------------------------------------

pub fn show_text_document_editor(ui: &mut Ui, app: &mut NoteSysApp, tab_idx: usize) {
    let ctx = ui.ctx().clone();
    let Some(doc_id) = app.open_docs.get(tab_idx).map(|d| d.notebook.id) else {
        return;
    };
    let mut sess = app
        .text_sessions
        .remove(&doc_id)
        .unwrap_or_else(EditorSession::new);
    let edit_id = egui::Id::unique(("rich_edit", doc_id));

    // ---- one-time init from the stored document
    {
        let doc = &mut app.open_docs[tab_idx];
        if !sess.initialised {
            sess.attrs = decode_runs(&doc.notebook.flow_attrs, char_len(&doc.notebook.flow_text));
            sess.prev_text = doc.notebook.flow_text.clone();
            sess.initialised = true;
        }
        // Make sure fonts the document uses are loaded.
        let mut wanted: BTreeSet<u16> = BTreeSet::new();
        wanted.insert(doc.notebook.flow_meta.default_font);
        wanted.insert(1);
        for a in &sess.attrs {
            if a.font != 0 {
                wanted.insert(a.font);
            }
        }
        app.font_book.ensure(&ctx, &wanted);
    }

    // ---- keyboard shortcuts (wired to the ACTUAL focused Block-Flow paragraph ID!)
    let mut acts: Vec<Act> = Vec::new();
    let active_blk_eid = app.open_docs[tab_idx]
        .notebook
        .word_data
        .blocks
        .get(sess.wc.active_block_idx)
        .map(|b| super::wordcraft_panels::block_edit_id(doc_id, b.id()))
        .unwrap_or(edit_id);
    let block_focused = ctx.memory(|m| m.has_focus(active_blk_eid));

    let inline_suggestion: Option<(usize, bool, String)> = if block_focused
        && let Some(crate::engine::wordcraft::DocBlock::Paragraph { text, .. }) = app.open_docs
            [tab_idx]
            .notebook
            .word_data
            .blocks
            .get(sess.wc.active_block_idx)
    {
        egui::TextEdit::load_state(&ctx, active_blk_eid)
            .and_then(|st| st.cursor.char_range())
            .filter(|r| r.primary.index == r.secondary.index)
            .and_then(|r| {
                let cidx: usize = r.primary.index.0;
                let before: String = text.chars().take(cidx).collect();
                crate::engine::intelligence::inline_math_suggestion(&before)
                    .map(|ans| (cidx, before.ends_with('='), ans))
            })
    } else {
        None
    };

    let mut pictures = brought(&ctx, block_focused || !ctx.egui_wants_keyboard_input());
    let may_write = sess.wc.view_mode != DocViewMode::ReadMode
        && !app.open_docs[tab_idx].notebook.word_data.read_only;
    let nothing_focused = may_write && ctx.memory(|m| m.focused().is_none());
    let has_cross_sel = sess.wc.cross_sel.is_some_and(|c| c.spans_multiple_blocks());
    // Tab changes the level of a list item only while nothing is written before the cursor.
    let at_marker =
        match (app.open_docs[tab_idx].notebook.word_data.blocks).get(sess.wc.active_block_idx) {
            Some(crate::engine::wordcraft::DocBlock::Paragraph { text, .. }) => {
                line_prefix(text).is_some_and(|p| sess.wc.active_sel.1 <= p.1)
            }
            _ => false,
        };
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("writing in a document"),
            (block_focused && may_write).then(|| ctx.cumulative_frame_nr()),
        )
    });
    ctx.input_mut(|i| {
        if block_focused && may_write {
            keys::take(i, &mut acts);
        }
        if i.consume_key(Modifiers::COMMAND, Key::S) {
            acts.push(Act::Save);
        }
        if i.consume_key(Modifiers::COMMAND, Key::P) {
            acts.push(Act::PrintDoc);
        }
        if i.consume_key(Modifiers::COMMAND, Key::H) {
            acts.push(Act::Replace);
        }
        if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::V) {
            acts.push(Act::PastePlain);
        }
        if has_cross_sel {
            if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                acts.push(Act::Outdent);
            } else if i.consume_key(Modifiers::NONE, Key::Tab) {
                acts.push(Act::Indent);
            } else if i.consume_key(Modifiers::NONE, Key::Backspace)
                || i.consume_key(Modifiers::NONE, Key::Delete)
            {
                acts.push(Act::DeleteCrossSel);
            } else if i.consume_key(Modifiers::COMMAND, Key::B) {
                acts.push(Act::Toggle(BOLD));
            } else if i.consume_key(Modifiers::COMMAND, Key::I) {
                acts.push(Act::Toggle(ITALIC));
            } else if i.consume_key(Modifiers::COMMAND, Key::U) {
                acts.push(Act::Toggle(UNDERLINE));
            }
        }
        // After a picture was put in, or a menu used, nothing has the cursor.
        if nothing_focused && !has_cross_sel {
            if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y)
            {
                acts.push(Act::Redo);
            } else if i.consume_key(Modifiers::COMMAND, Key::Z) {
                acts.push(Act::Undo);
            }
        }
        if block_focused && !has_cross_sel {
            if i.consume_key(Modifiers::COMMAND, Key::B) {
                acts.push(Act::Toggle(BOLD));
            }
            if i.consume_key(Modifiers::COMMAND, Key::I) {
                acts.push(Act::Toggle(ITALIC));
            }
            if i.consume_key(Modifiers::COMMAND, Key::U) {
                acts.push(Act::Toggle(UNDERLINE));
            }
            if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                acts.push(Act::Redo);
            } else if i.consume_key(Modifiers::COMMAND, Key::Z) {
                acts.push(Act::Undo);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Y) {
                acts.push(Act::Redo);
            }
            if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                acts.push(Act::Outdent);
            } else if at_marker && i.consume_key(Modifiers::NONE, Key::Tab) {
                acts.push(Act::Indent);
            } else if let Some((_, needs_space, ans)) = &inline_suggestion
                && i.consume_key(Modifiers::NONE, Key::Tab)
            {
                let ins = if *needs_space {
                    format!(" {ans}")
                } else {
                    ans.clone()
                };
                acts.push(Act::Insert(ins));
            }
        }
    });
    if app.open_docs[tab_idx].doc_search_open {
        app.open_docs[tab_idx].doc_search_open = false;
        acts.push(Act::Find);
    }

    // ---- ribbon: compute live `cur` style from the ACTIVE Block-Flow paragraph & typing state!
    let meta_now = app.open_docs[tab_idx].notebook.flow_meta;
    let cur = sess.wc.typing_style.unwrap_or_else(|| {
        if let Some(crate::engine::wordcraft::DocBlock::Paragraph { text, runs, .. }) = app
            .open_docs[tab_idx]
            .notebook
            .word_data
            .blocks
            .get(sess.wc.active_block_idx)
        {
            let plen = char_len(text);
            let (a, b) = sess.wc.active_sel;
            let idx = if a != b {
                a.min(b)
            } else {
                a.saturating_sub(1)
            };
            style_at(runs, idx.min(plen.saturating_sub(1)))
        } else {
            CharStyle::default()
        }
    });
    let page_bg = paper_colors(meta_now.paper).0;
    let _ = page_bg;
    let stt_active = app.stt.is_active();
    Frame::new()
        .fill(bg_canvas_backdrop())
        .inner_margin(Margin::symmetric(8, 8))
        .show(ui, |ui| {
            super::floating::header(ui, "document bars", bg_canvas_backdrop(), |ui| {
                let mut setup_dirty = false;
                let reading = sess.wc.view_mode == DocViewMode::ReadMode;
                if reading && !sess.wc.focus_mode {
                    ui.horizontal(|ui| {
                        let title = &app.open_docs[tab_idx].notebook.title;
                        ui.label(RichText::new(title).size(14.0).color(text_secondary()));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if super::widgets::tool_chip(ui, "Edit", true).clicked() {
                                sess.wc.view_mode = DocViewMode::PrintLayout;
                            }
                        });
                    });
                } else if sess.wc.focus_mode {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if super::widgets::tool_chip(ui, "Exit Focus", true).clicked() {
                                sess.wc.focus_mode = false;
                            }
                        });
                    });
                } else {
                    let doc_ref = &mut app.open_docs[tab_idx];
                    let doc_title = doc_ref.notebook.title.clone();
                    setup_dirty = ribbon(
                        ui,
                        doc_id,
                        &doc_title,
                        &mut sess,
                        &app.font_book,
                        &meta_now,
                        &mut doc_ref.notebook.page_setup,
                        &mut doc_ref.notebook.word_data,
                        cur,
                        stt_active,
                        &mut acts,
                    );
                }
                if sess.wc.hf_editor_open && !sess.wc.focus_mode && !reading {
                    setup_dirty |= super::wordcraft_panels::show_hf_inline_bar(
                        ui,
                        &mut app.open_docs[tab_idx].notebook.page_setup,
                        &mut sess.wc.hf_editor_open,
                    );
                }
                if setup_dirty {
                    app.open_docs[tab_idx].dirty = true;
                }
                if sess.find_open {
                    find_bar(
                        ui,
                        &mut sess,
                        &app.open_docs[tab_idx].notebook.flow_text,
                        &mut acts,
                    );
                }
            });
            ui.add_space(8.0);
            page(
                ui,
                app,
                tab_idx,
                &mut sess,
                edit_id,
                &mut acts,
                inline_suggestion.as_ref().map(|(c, _, a)| (*c, a.as_str())),
            );
        });

    // ---- apply actions that need app-level access
    let mut summary_for: Option<usize> = None;
    let mut gen_cards = false;
    let mut toggle_dictate = false;
    let mut save_native = false;
    let mut open_translate = false;
    let mut ins_grid_tbl: Option<(usize, usize)> = None;
    let mut ins_image = false;
    let mut ins_eq = false;
    let mut ins_chart = false;
    let mut ins_smartart = false;
    let mut ins_wordart = false;
    let mut ins_float = None;
    let mut ins_form: Option<u8> = None;
    let mut print_doc = false;
    let mut read_aloud = false;
    let mut podcast = false;
    let mut new_window = false;
    let mut export: Option<&'static str> = None;
    for a in &acts {
        match a {
            Act::Summarize(n) => summary_for = Some(*n),
            Act::Cards => gen_cards = true,
            Act::Dictate => toggle_dictate = true,
            Act::Save => save_native = true,
            Act::TranslateDoc => open_translate = true,
            Act::InsertGridTable(r, c) => ins_grid_tbl = Some((*r, *c)),
            Act::InsertImage => ins_image = true,
            Act::InsertEquation => ins_eq = true,
            Act::InsertChart => ins_chart = true,
            Act::InsertSmartArt => ins_smartart = true,
            Act::InsertWordArt => ins_wordart = true,
            Act::InsertFloat(shape) => ins_float = Some(*shape),
            Act::InsertFormControl(k) => ins_form = Some(*k),
            Act::PrintDoc => print_doc = true,
            Act::ReadAloud => read_aloud = true,
            Act::Podcast => podcast = true,
            Act::NewWindow => new_window = true,
            Act::Export(k) => export = Some(k),
            _ => {}
        }
    }
    if save_native {
        sess.flush_into_notebook(&mut app.open_docs[tab_idx].notebook);
        app.open_docs[tab_idx].dirty = true;
        app.save_and_tell(tab_idx);
    }
    if toggle_dictate {
        app.toggle_dictation();
    }
    if read_aloud {
        if crate::engine::audio::is_reading_aloud() {
            crate::engine::audio::stop_reading_aloud();
        } else if let Err(e) =
            crate::engine::audio::read_aloud(&app.open_docs[tab_idx].notebook.flow_text)
        {
            app.notify(e);
        }
    }
    if podcast {
        let nb = &app.open_docs[tab_idx].notebook;
        let (title, text) = (nb.title.clone(), nb.flow_text.clone());
        if text.trim().is_empty() {
            app.notify("Write something first, then make a podcast of it");
        } else if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{title}.wav"))
            .add_filter(crate::i18n::say("Audio"), &["wav"])
            .save_file()
        {
            app.notify("Recording the podcast\u{2026}");
            let ctx = ui.ctx().clone();
            crate::engine::job_pool::JobPool::global().spawn_background(move || {
                let msg = match crate::engine::audio::synthesize_podcast_wav(&title, &text, &path) {
                    Ok(_) => crate::i18n::fill("Podcast saved to {}", &[&path.display()]),
                    Err(e) => e,
                };
                ctx.data_mut(|d| d.insert_temp(podcast_msg_id(), msg));
                ctx.request_repaint();
            });
        }
    }
    if let Some(msg) = ui.data_mut(|d| d.remove_temp::<String>(podcast_msg_id())) {
        app.notify(msg);
    }
    if new_window {
        sess.flush_into_notebook(&mut app.open_docs[tab_idx].notebook);
        app.save_open_doc(tab_idx);
        let id = app.open_docs[tab_idx].notebook.id.to_string();
        let opened = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(["--new-window", &id])
                .spawn()
        });
        if opened.is_err() {
            app.notify("Could not open a new window");
        }
    }
    if let Some(n) = summary_for {
        app.text_summary_output = local_summarize(&app.open_docs[tab_idx].notebook.flow_text, n);
    }
    if gen_cards {
        let cards = generate_flashcards_from_notebook(&app.open_docs[tab_idx].notebook);
        let count = cards.len();
        if count > 0 {
            let mut deck = FlashcardDeck::new(crate::i18n::fill(
                "{} — Study Deck",
                &[&(app.open_docs[tab_idx].notebook.title)],
            ));
            deck.cards = cards;
            app.library.flashcard_decks.push(deck);
            app.persist_library();
            let noun = if count == 1 {
                crate::i18n::say("flashcard")
            } else {
                crate::i18n::say("flashcards")
            };
            app.notify(crate::i18n::fill(
                "Generated {count} {noun} in Study & Decks!",
                &[&count, &noun],
            ));
        } else {
            app.notify("Add 'Term: Definition' lines to auto-generate flashcards.");
        }
    }
    if open_translate {
        let sample = app.open_docs[tab_idx].notebook.flow_text.clone();
        app.open_translate(Some(sample));
    }
    if let Some((r, c)) = ins_grid_tbl {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let tid = doc.notebook.word_data.alloc_id();
        let mut table = crate::engine::wordcraft::DocTable::new(tid, r, c);
        table.rows[0].iter_mut().for_each(String::clear);
        let tables = doc.notebook.word_data.blocks.iter();
        let n = 1 + tables
            .filter(|b| matches!(b, crate::engine::wordcraft::DocBlock::Table(_)))
            .count();
        table.caption = crate::i18n::fill("Table {n}", &[&n]);
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::Table(table),
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify(crate::i18n::fill("Inserted a {r}×{c} table", &[&r, &c]));
    }
    if ins_image
        && let Some(paths) = rfd::FileDialog::new()
            .add_filter(crate::i18n::say("Pictures"), &PICTURES)
            .pick_files()
    {
        for path in paths {
            if let Ok(bytes) = std::fs::read(&path) {
                pictures.push((picture_name(&path), bytes, 1.0));
            }
        }
    }
    let many = pictures.len();
    for (name, bytes, dots) in pictures {
        if !insert_picture(app, &mut sess, tab_idx, (&name, bytes, dots)) {
            app.notify("This picture cannot be read");
        } else if many == 1 {
            app.notify("Picture added. Click it to change its size and place");
        }
    }
    if ins_eq {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let oid = doc.notebook.word_data.alloc_id();
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::Equation {
                id: oid,
                latex: r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}".to_owned(),
                caption: String::new(),
                numbered: true,
            },
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify("Inserted rendered LaTeX equation");
    }
    if ins_chart {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let cid = doc.notebook.word_data.alloc_id();
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::Chart(crate::engine::wordcraft::DocChart::sample(
                cid,
            )),
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify("Inserted interactive vector chart");
    }
    if ins_smartart {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let sid = doc.notebook.word_data.alloc_id();
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::SmartArt(
                crate::engine::wordcraft::DocSmartArt::sample(sid),
            ),
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify("Inserted SmartArt diagram");
    }
    if let Some(shape) = ins_float {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let words = &mut doc.notebook.word_data;
        let mut float = crate::engine::wordcraft::Floating::new(words.alloc_id(), shape);
        // Each new one lies a little lower, so that none hides another.
        let others = words
            .blocks
            .iter()
            .filter(|b| matches!(b, crate::engine::wordcraft::DocBlock::Float(_)));
        let step = (others.count() % 8) as f32 * 8.0;
        float.x_mm += step;
        float.y_mm += step;
        // The cursor stays in the text it was in.
        words.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::Float(float),
        );
    }
    if ins_wordart {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let wid = doc.notebook.word_data.alloc_id();
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::WordArt(
                crate::engine::wordcraft::DocWordArt::sample(wid),
            ),
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify("Inserted WordArt header");
    }
    if let Some(fk) = ins_form {
        use crate::engine::wordcraft::{DocBlock, DocFormControl, FormControlKind};
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let fid = doc.notebook.word_data.alloc_id();
        let fc = match fk {
            0 => DocFormControl {
                id: fid,
                label: crate::i18n::say("Approved").into(),
                kind: FormControlKind::Checkbox { checked: false },
            },
            1 => DocFormControl {
                id: fid,
                label: crate::i18n::say("Status").into(),
                kind: FormControlKind::Dropdown {
                    options: vec![
                        crate::i18n::say("Draft").into(),
                        crate::i18n::say("In Review").into(),
                        crate::i18n::say("Final").into(),
                    ],
                    selected: 0,
                },
            },
            2 => DocFormControl {
                id: fid,
                label: crate::i18n::say("Date").into(),
                kind: FormControlKind::DatePicker {
                    iso_date: chrono::Local::now().format("%Y-%m-%d").to_string(),
                },
            },
            _ => DocFormControl {
                id: fid,
                label: crate::i18n::say("Reviewer").into(),
                kind: FormControlKind::TextField {
                    value: String::new(),
                    placeholder: crate::i18n::say("Enter name…").into(),
                },
            },
        };
        sess.wc.active_block_idx = doc
            .notebook
            .word_data
            .insert_block_after(sess.wc.active_block_idx, DocBlock::FormControl(fc));
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify("Inserted form content control");
    }
    if print_doc {
        let d = &app.open_docs[tab_idx];
        let pdf_bytes = crate::engine::wordcraft::export_text_document_pdf(
            &d.notebook.title,
            &d.notebook.flow_text,
            &d.notebook.flow_meta,
            &d.notebook.page_setup,
            &d.notebook.word_data,
            &d.assets,
        );
        crate::ui::studios::core_overlays::open_print_dialog(&ctx, Some(pdf_bytes));
    }
    if let Some(kind) = export {
        sess.flush_into_notebook(&mut app.open_docs[tab_idx].notebook);
        let d = &app.open_docs[tab_idx];
        let (title, text, meta) = (
            d.notebook.title.clone(),
            d.notebook.flow_text.clone(),
            d.notebook.flow_meta,
        );
        // RTF and HTML have no theme of their own, so the themed colours are written out.
        let mut themed = sess.attrs.clone();
        for c in &mut themed {
            c.color = d.notebook.word_data.theme.tint(c.color);
        }
        let hyphenate = d.notebook.page_setup.hyphenation;
        let (ext, body) = match kind {
            "rtf" => ("rtf", to_rtf(&text, &themed, &meta)),
            "html" => ("html", to_html(&title, &text, &themed, &meta, hyphenate)),
            "md" => ("md", crate::engine::docx::to_markdown(&text, &sess.attrs)),
            "pdf" | "pdf_a" => {
                let pdf_a = kind == "pdf_a";
                let suggested = if pdf_a {
                    format!("{title} (PDF-A).pdf")
                } else {
                    format!("{title}.pdf")
                };
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(suggested)
                    .add_filter("PDF", &["pdf"])
                    .save_file()
                {
                    let opts = crate::engine::wordcraft::PdfExportOptions {
                        tagged: true,
                        pdf_a,
                        lang: Some(crate::i18n::active().bcp47().to_owned()),
                    };
                    let setup = d.notebook.page_setup.clone();
                    let word_data = d.notebook.word_data.clone();
                    let assets = d.assets.clone();
                    let display = path.display().to_string();
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        let bytes = crate::engine::wordcraft::export_text_document_pdf_with_options(
                            &title, &text, &meta, &setup, &word_data, &assets, &opts,
                        );
                        if let Err(e) = crate::model::archive::write_file_atomically(&path, &bytes)
                        {
                            log_warn!(
                                "export",
                                "PDF export write failed for {}: {e}",
                                path.display()
                            );
                        } else {
                            log_info!("export", "Exported PDF to {}", path.display());
                        }
                    });
                    app.notify(crate::i18n::fill("Exporting {display}…", &[&display]));
                }
                app.text_sessions.insert(doc_id, sess);
                return;
            }
            "epub" => match crate::engine::wordcraft_formats::export_epub(
                &title,
                &text,
                &d.notebook.word_data,
                hyphenate,
            ) {
                Ok(bytes) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{title}.epub"))
                        .add_filter("EPUB", &["epub"])
                        .save_file()
                    {
                        let display = path.display().to_string();
                        crate::engine::job_pool::JobPool::global().spawn_background(move || {
                            if let Err(e) = std::fs::write(&path, bytes) {
                                log_warn!(
                                    "export",
                                    "EPUB export write failed for {}: {e}",
                                    path.display()
                                );
                            } else {
                                log_info!("export", "Exported EPUB to {}", path.display());
                            }
                        });
                        app.notify(crate::i18n::fill("Exporting {display}…", &[&display]));
                    }
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
                Err(e) => {
                    app.notify(crate::i18n::fill("Export failed: {e}", &[&e]));
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
            },
            "wordml" => (
                "xml",
                crate::engine::wordcraft_formats::export_wordml2003(
                    &title,
                    &text,
                    &d.notebook.word_data,
                ),
            ),
            "odt" => {
                match crate::engine::wordcraft::export_odt(&title, &text, &d.notebook.word_data) {
                    Ok(bytes) => {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("{title}.odt"))
                            .add_filter(crate::i18n::say("OpenDocument"), &["odt"])
                            .save_file()
                        {
                            let display = path.display().to_string();
                            crate::engine::job_pool::JobPool::global().spawn_background(
                                move || {
                                    if let Err(e) = std::fs::write(&path, bytes) {
                                        log_warn!(
                                            "export",
                                            "ODT export write failed for {}: {e}",
                                            path.display()
                                        );
                                    } else {
                                        log_info!("export", "Exported ODT to {}", path.display());
                                    }
                                },
                            );
                            app.notify(crate::i18n::fill("Exporting {display}…", &[&display]));
                        }
                        app.text_sessions.insert(doc_id, sess);
                        return;
                    }
                    Err(e) => {
                        app.notify(crate::i18n::fill("Export failed: {e}", &[&e]));
                        app.text_sessions.insert(doc_id, sess);
                        return;
                    }
                }
            }
            "docx" | "docx_locked" => match crate::engine::docx::to_docx_full(
                &title,
                &text,
                &sess.attrs,
                &meta,
                &d.notebook.page_setup,
                &d.notebook.word_data,
                &d.assets,
            ) {
                Ok(bytes) if kind == "docx_locked" => {
                    app.overlays_ui.word_lock = Some(crate::ui::word_lock::Ask::Save(
                        bytes,
                        title.clone(),
                        String::new(),
                        String::new(),
                    ));
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
                Ok(bytes) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{title}.docx"))
                        .add_filter("docx", &["docx"])
                        .save_file()
                    {
                        let display = path.display().to_string();
                        crate::engine::job_pool::JobPool::global().spawn_background(move || {
                            if let Err(e) = std::fs::write(&path, bytes) {
                                log_warn!(
                                    "export",
                                    "DOCX export write failed for {}: {e}",
                                    path.display()
                                );
                            } else {
                                log_info!("export", "Exported DOCX to {}", path.display());
                            }
                        });
                        app.notify(crate::i18n::fill("Exporting {display}…", &[&display]));
                    }
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
                Err(e) => {
                    app.notify(crate::i18n::fill("Export failed: {e}", &[&e]));
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
            },
            _ => ("txt", text),
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{title}.{ext}"))
            .add_filter(ext, &[ext])
            .save_file()
        {
            let display = path.display().to_string();
            crate::engine::job_pool::JobPool::global().spawn_background(move || {
                if let Err(e) = std::fs::write(&path, body) {
                    log_warn!(
                        "export",
                        "Text export write failed for {}: {e}",
                        path.display()
                    );
                } else {
                    log_info!("export", "Exported document to {}", path.display());
                }
            });
            app.notify(crate::i18n::fill("Exporting {display}…", &[&display]));
        }
    }

    app.text_sessions.insert(doc_id, sess);
}

#[cfg(test)]
mod tests {
    use super::session::GalleyCacheKey;
    use super::*;
    use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn flush_into_notebook_encodes_dirty_attrs_and_clears_flag() {
        let mut nb = Notebook::new(
            "Notes",
            None,
            CoverStyle::Navy,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.flow_text = "Hello world".to_string();
        let mut sess = EditorSession::new();
        sess.initialised = true;
        sess.attrs = vec![
            CharStyle {
                flags: BOLD,
                ..Default::default()
            },
            CharStyle {
                flags: BOLD,
                ..Default::default()
            },
            CharStyle {
                flags: ITALIC,
                ..Default::default()
            },
        ];
        sess.attrs_dirty = true;

        sess.flush_into_notebook(&mut nb);

        assert!(!sess.attrs_dirty);
        assert_eq!(nb.flow_attrs.len(), 2);
        let decoded = decode_runs(&nb.flow_attrs, char_len(&nb.flow_text));
        assert_eq!(decoded[0].flags, BOLD);
        assert_eq!(decoded[2].flags, ITALIC);
    }

    #[test]
    fn galley_cache_key_invalidates_when_font_atlas_resizes() {
        let base = GalleyCacheKey {
            text_sig: 42,
            text_len: 12,
            attrs_rev: 1,
            wrap_bits: 500.0_f32.to_bits(),
            zoom_bits: 1.0_f32.to_bits(),
            ppp_bits: 1.0_f32.to_bits(),
            font_book_rev: 1,
            font_atlas_size: [1024, 512],
            meta_align: 0,
            meta_paper: 0,
            meta_font: 8,
            meta_size: 12,
            meta_spacing_bits: 1.2_f32.to_bits(),
            find_sig: 0,
            cur_match: 0,
            dark: true,
        };
        let resized = GalleyCacheKey {
            font_atlas_size: [1024, 1024],
            ..base
        };
        assert_ne!(
            base, resized,
            "font atlas resize must invalidate cached galley"
        );
    }
}
