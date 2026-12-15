//! Modular Word-style rich text editor for "Text Document" notebooks.
//!
//! - [`session`]: font catalog, `FontBook`, `EditorSession`, undo/redo snapshots, and galley caching
//! - [`ribbon`]: Word ribbon toolbar, inspector text panel, swatches, and find & replace bar
//! - [`page_view`]: WYSIWYG paginated canvas layout and direct rich-text editing

mod page_view;
mod ribbon;
mod session;
use session::CATALOG;

pub use session::{EditorSession, FontBook};

use crate::engine::intelligence::generate_flashcards_from_notebook;
use crate::engine::intelligence::local_summarize;
use crate::engine::richtext::*;
use crate::model::library::FlashcardDeck;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use egui::Align;
use egui::Color32;
use egui::Frame;
use egui::Key;
use egui::Margin;
use egui::Modifiers;
use egui::Ui;
use egui::epaint::text::LayoutJob;
use egui::epaint::text::TextFormat;
use page_view::page;
use ribbon::find_bar;
use ribbon::ribbon;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone)]
#[allow(dead_code)]
pub(super) enum Act {
    Toggle(u8),
    Size(u8),
    SizeDelta(i8),
    Font(u8),
    Color(u32),
    Highlight(u32),
    ClearFormat,
    Preset(ParaStyle),
    Bullet,
    Number,
    Check,
    Indent,
    Outdent,
    Align(u8),
    Spacing(f32),
    Paper(u8),
    Undo,
    Redo,
    Cut,
    Copy,
    SelectAll,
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
    InsertImage,
    InsertEquation,
    InsertChart,
    InsertFormControl(u8),
    PrintDoc,
    PastePlain,
    DropCap,
    InsertSmartArt,
    InsertWordArt,
    DeleteCrossSel,
}

pub(super) use crate::engine::styles::{
    ParaStyle, counts, next_footnote_number, outline, reading_time_label, toc_text,
};

pub(super) const SIZES: [u8; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 32, 36, 48, 72];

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

pub(super) fn paper_colors(paper: u8) -> (Color32, Color32) {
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

pub(super) fn px(pt: u8, zoom: f32) -> f32 {
    pt as f32 * 1.3333 * zoom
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
    let edit_id = egui::Id::new(("rich_edit", doc_id));

    // ---- one-time init from the stored document
    {
        let doc = &mut app.open_docs[tab_idx];
        if !sess.initialised {
            sess.attrs = decode_runs(&doc.notebook.flow_attrs, char_len(&doc.notebook.flow_text));
            sess.prev_text = doc.notebook.flow_text.clone();
            sess.initialised = true;
        }
        // Make sure fonts the document uses are loaded.
        let mut wanted: BTreeSet<u8> = BTreeSet::new();
        wanted.insert(doc.notebook.flow_meta.default_font);
        wanted.insert(1);
        for a in &sess.attrs {
            if a.font != 0 {
                wanted.insert(a.font);
            }
        }
        // While the Text panel is open, load every installed font so the picker can show each
        // family in its own typeface.
        if sess.panel_open {
            wanted.extend(CATALOG.iter().map(|c| c.0));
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
                let cidx = r.primary.index;
                let before: String = text.chars().take(cidx).collect();
                crate::engine::intelligence::inline_math_suggestion(&before)
                    .map(|ans| (cidx, before.ends_with('='), ans))
            })
    } else {
        None
    };

    let has_cross_sel = sess.wc.cross_sel.is_some_and(|c| c.spans_multiple_blocks());
    let mut copy_cross_text: Option<String> = None;
    ctx.input_mut(|i| {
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
            if i.consume_key(Modifiers::COMMAND, Key::C) {
                if let Some(cs) = sess.wc.cross_sel {
                    copy_cross_text =
                        Some(cs.extract_text(&app.open_docs[tab_idx].notebook.word_data.blocks));
                }
            } else if i.consume_key(Modifiers::COMMAND, Key::X) {
                if let Some(cs) = sess.wc.cross_sel {
                    copy_cross_text =
                        Some(cs.extract_text(&app.open_docs[tab_idx].notebook.word_data.blocks));
                    acts.push(Act::DeleteCrossSel);
                }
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
            if i.consume_key(Modifiers::COMMAND, Key::E) {
                acts.push(Act::Align(1));
            }
            if i.consume_key(Modifiers::COMMAND, Key::L) {
                acts.push(Act::Align(0));
            }
            if i.consume_key(Modifiers::COMMAND, Key::R) {
                acts.push(Act::Align(2));
            }
            if i.consume_key(Modifiers::COMMAND, Key::Enter) {
                acts.push(Act::Insert("\n\x0C\n".into()));
            }
            if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                acts.push(Act::Outdent);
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
    if let Some(txt) = copy_cross_text {
        ctx.copy_text(txt);
    }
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
        .inner_margin(Margin::symmetric(20, 12))
        .show(ui, |ui| {
            let mut setup_dirty = false;
            if sess.wc.focus_mode {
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
            if sess.wc.hf_editor_open && !sess.wc.focus_mode {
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
    let mut ins_form: Option<u8> = None;
    let mut print_doc = false;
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
            Act::InsertFormControl(k) => ins_form = Some(*k),
            Act::PrintDoc => print_doc = true,
            Act::Export(k) => export = Some(k),
            _ => {}
        }
    }
    if save_native {
        sess.flush_into_notebook(&mut app.open_docs[tab_idx].notebook);
        app.open_docs[tab_idx].dirty = true;
        app.save_open_doc_async(tab_idx);
        app.notify("Saving…");
    }
    if toggle_dictate {
        app.toggle_dictation();
    }
    if let Some(n) = summary_for {
        app.text_summary_output = local_summarize(&app.open_docs[tab_idx].notebook.flow_text, n);
    }
    if gen_cards {
        let cards = generate_flashcards_from_notebook(&app.open_docs[tab_idx].notebook);
        let count = cards.len();
        if count > 0 {
            let mut deck = FlashcardDeck::new(format!(
                "{} — Study Deck",
                app.open_docs[tab_idx].notebook.title
            ));
            deck.cards = cards;
            app.library.flashcard_decks.push(deck);
            app.persist_library();
            app.notify(format!("Generated {count} flashcards in Study & Decks!"));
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
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::Table(crate::engine::wordcraft::DocTable::new(
                tid, r, c,
            )),
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify(format!("Inserted inline {r}×{c} formula table"));
    }
    if ins_image
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg"])
            .pick_file()
        && let Ok(bytes) = std::fs::read(&path)
    {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        sess.wc.push_block_undo(&doc.notebook.word_data.blocks);
        let oid = doc.notebook.word_data.alloc_id();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
        let key = format!("word_img_{oid}.{ext}");
        doc.assets.files.insert(key.clone(), bytes);
        let cap = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Figure")
            .to_owned();
        sess.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
            sess.wc.active_block_idx,
            crate::engine::wordcraft::DocBlock::Image {
                id: oid,
                asset_key: key,
                width_pct: 0.72,
                align: 1,
                wrap: crate::engine::wordcraft::ImageWrap::Inline,
                side_note: String::new(),
                caption: format!("Figure {oid}: {cap}"),
            },
        );
        let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
        doc.notebook.flow_text = ft;
        sess.attrs = fa;
        sess.attrs_dirty = true;
        doc.notebook.touch();
        doc.dirty = true;
        app.notify("Inserted inline image");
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
                label: "Approved".into(),
                kind: FormControlKind::Checkbox { checked: false },
            },
            1 => DocFormControl {
                id: fid,
                label: "Status".into(),
                kind: FormControlKind::Dropdown {
                    options: vec!["Draft".into(), "In Review".into(), "Final".into()],
                    selected: 0,
                },
            },
            2 => DocFormControl {
                id: fid,
                label: "Date".into(),
                kind: FormControlKind::DatePicker {
                    iso_date: chrono::Local::now().format("%Y-%m-%d").to_string(),
                },
            },
            _ => DocFormControl {
                id: fid,
                label: "Reviewer".into(),
                kind: FormControlKind::TextField {
                    value: String::new(),
                    placeholder: "Enter name…".into(),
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
        let tmp_path = std::env::temp_dir().join(format!("notesys_print_{}.pdf", d.notebook.id));
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            if let Err(e) = std::fs::write(&tmp_path, &pdf_bytes)
                .map_err(|e| e.to_string())
                .and_then(|()| notesys_print::print_pdf(&tmp_path))
            {
                log_warn!("print", "Background print failed: {e}");
            }
        });
        app.notify("Sending document to system printer\u{2026}");
    }
    if let Some(kind) = export {
        sess.flush_into_notebook(&mut app.open_docs[tab_idx].notebook);
        let d = &app.open_docs[tab_idx];
        let (title, text, meta) = (
            d.notebook.title.clone(),
            d.notebook.flow_text.clone(),
            d.notebook.flow_meta,
        );
        let (ext, body) = match kind {
            "rtf" => ("rtf", to_rtf(&text, &sess.attrs, &meta)),
            "html" => ("html", to_html(&title, &text, &sess.attrs, &meta)),
            "md" => ("md", crate::engine::docx::to_markdown(&text, &sess.attrs)),
            "pdf" => {
                let bytes = crate::engine::wordcraft::export_text_document_pdf(
                    &title,
                    &text,
                    &meta,
                    &d.notebook.page_setup,
                    &d.notebook.word_data,
                    &d.assets,
                );
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(format!("{title}.pdf"))
                    .add_filter("PDF", &["pdf"])
                    .save_file()
                {
                    let display = path.display().to_string();
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        if let Err(e) = std::fs::write(&path, bytes) {
                            log_warn!(
                                "export",
                                "PDF export write failed for {}: {e}",
                                path.display()
                            );
                        } else {
                            log_info!("export", "Exported PDF to {}", path.display());
                        }
                    });
                    app.notify(format!("Exporting {display}\u{2026}"));
                }
                app.text_sessions.insert(doc_id, sess);
                return;
            }
            "epub" => match crate::engine::wordcraft_formats::export_epub(
                &title,
                &text,
                &d.notebook.word_data,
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
                        app.notify(format!("Exporting {display}\u{2026}"));
                    }
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
                Err(e) => {
                    app.notify(format!("Export failed: {e}"));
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
                            .add_filter("OpenDocument", &["odt"])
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
                            app.notify(format!("Exporting {display}\u{2026}"));
                        }
                        app.text_sessions.insert(doc_id, sess);
                        return;
                    }
                    Err(e) => {
                        app.notify(format!("Export failed: {e}"));
                        app.text_sessions.insert(doc_id, sess);
                        return;
                    }
                }
            }
            "docx" => match crate::engine::docx::to_docx_full(
                &title,
                &text,
                &sess.attrs,
                &meta,
                &d.notebook.page_setup,
                &d.notebook.word_data,
                &d.assets,
            ) {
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
                        app.notify(format!("Exporting {display}\u{2026}"));
                    }
                    app.text_sessions.insert(doc_id, sess);
                    return;
                }
                Err(e) => {
                    app.notify(format!("Export failed: {e}"));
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
            app.notify(format!("Exporting {display}\u{2026}"));
        }
    }

    app.text_sessions.insert(doc_id, sess);
}

/// Validate UTF-8 byte run boundaries before laying out through the current egui font cache.
pub fn editor_galley(
    ui: &egui::Ui,
    text: &str,
    wrap_width: f32,
    default: &TextFormat,
    runs: &[(std::ops::Range<usize>, TextFormat)],
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.text.push_str(text);
    job.sections.reserve(runs.len().saturating_add(1));
    let mut cursor = 0;
    for (range, format) in runs {
        if range.start < cursor
            || range.start >= range.end
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            job.sections.clear();
            cursor = 0;
            break;
        }
        if cursor < range.start {
            job.sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: cursor..range.start,
                format: default.clone(),
            });
        }
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: range.clone(),
            format: format.clone(),
        });
        cursor = range.end;
    }
    if cursor < text.len() || text.is_empty() {
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: cursor..text.len(),
            format: default.clone(),
        });
    }
    ui.fonts(|fonts| fonts.layout_job(job))
}

#[cfg(test)]
mod tests {
    use super::session::GalleyCacheKey;
    use super::*;
    use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};
    use egui::epaint::text::FontId;

    #[test]
    fn invalid_style_boundaries_fall_back_to_complete_text() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let default = TextFormat::simple(FontId::proportional(13.0), Color32::BLACK);
                let galley =
                    editor_galley(ui, "Aé🙂B", 100.0, &default, &[(2..3, default.clone())]);
                assert_eq!(galley.job.text, "Aé🙂B");
                assert_eq!(galley.job.sections.len(), 1);
                assert_eq!(galley.job.sections[0].byte_range, 0..8);
            });
        });
    }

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
