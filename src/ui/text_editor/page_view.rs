//! WYSIWYG paginated document canvas and rich-text editing.

use super::Act;
use super::marked;
use super::paper_colors;
use super::reading_time_label;
use super::session::EditorSession;
use crate::engine::richtext::*;
use crate::ui::spoken::Tip as _;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use egui::Align;
use egui::CornerRadius;
use egui::Frame;
use egui::Key;
use egui::Margin;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use std::collections::BTreeSet;

/// The link at the cursor, or a new one for what is marked.
fn link_here(
    wc: &crate::engine::wordcraft::WordCraftState,
    blocks: &[crate::engine::wordcraft::DocBlock],
) -> Option<(String, String, usize, (usize, usize))> {
    let at = wc.active_block_idx;
    let Some(crate::engine::wordcraft::DocBlock::Paragraph { text, .. }) = blocks.get(at) else {
        return None;
    };
    let n = char_len(text);
    let (a, b) = (wc.active_sel.0.min(n), wc.active_sel.1.min(n));
    let words = |a: usize, b: usize| text.chars().skip(a).take(b - a).collect::<String>();
    let here = crate::engine::wordcraft::marks_in(text).into_iter();
    let mut here = here.filter(|m| !m.address.is_empty() && m.all.start < b && a < m.all.end);
    Some(match here.next() {
        Some(m) => {
            let shown = words(m.shown.start, m.shown.end);
            (shown, m.address, at, (m.all.start, m.all.end))
        }
        None => (words(a, b), String::new(), at, (a, b)),
    })
}

/// How a link is written in the text. `None` if the address is not one.
fn link_text(words: &str, address: &str) -> Option<String> {
    let address = address.trim();
    if address.is_empty() {
        return None;
    }
    let address = if address.contains("://") || address.starts_with("mailto:") {
        address.to_owned()
    } else if address.contains('@') && !address.contains('/') {
        format!("mailto:{address}")
    } else {
        format!("https://{address}")
    };
    if !["http://", "https://", "mailto:"]
        .iter()
        .any(|s| address.starts_with(s))
    {
        return None;
    }
    let address = address
        .replace('(', "%28")
        .replace(')', "%29")
        .replace(' ', "%20");
    let address: String = address.chars().filter(|c| !c.is_control()).collect();
    let words = words.replace(['[', ']', '\n'], "");
    let words = if words.trim().is_empty() {
        &address
    } else {
        &words
    };
    Some(format!("[{words}]({address})"))
}

fn link_window(
    ctx: &egui::Context,
    doc: &mut crate::ui::state::OpenDocument,
    s: &mut EditorSession,
) {
    let Some((mut words, mut address, at, (a, b))) = s.wc.draft_link.take() else {
        return;
    };
    let known = !address.is_empty();
    let opened = egui::Id::unique("link window known");
    let changes: bool = ctx.data(|d| d.get_temp(opened)).unwrap_or(known);
    ctx.data_mut(|d| d.insert_temp(opened, changes));
    let (mut done, mut remove) = (false, false);
    let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let out = crate::ui::widgets::sheet(ctx, "link_window", "Link", "Apply", 400.0, 360.0, |ui| {
        ui.label(crate::i18n::say("Text to show"));
        ui.add(line_edit(&mut words).desired_width(f32::INFINITY));
        ui.add_space(8.0);
        ui.label(crate::i18n::say("Address"));
        let field = line_edit(&mut address)
            .desired_width(f32::INFINITY)
            .hint_text("https://");
        let r = ui.add(field);
        let first = egui::Id::unique("link window focus");
        if ui.data(|d| d.get_temp::<bool>(first)).is_none() {
            r.request_focus();
            ui.data_mut(|d| d.insert_temp(first, true));
        }
        done = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if changes {
            ui.add_space(12.0);
            remove = crate::ui::widgets::full_width_button(
                ui,
                None,
                crate::i18n::say("Remove link"),
                false,
                false,
            )
            .clicked();
        }
    });
    done |= out.done;
    close |= out.cancel;
    let text = if close {
        None
    } else if remove {
        Some(words.clone())
    } else {
        link_text(&words, &address).filter(|_| done)
    };
    if let Some(text) = text {
        let data = &mut doc.notebook.word_data;
        s.wc.push_undo_step(&data.blocks);
        let look = match data.blocks.get(at) {
            Some(crate::engine::wordcraft::DocBlock::Paragraph { runs, .. }) => {
                style_at(runs, if a < b { a } else { a.saturating_sub(1) })
            }
            _ => CharStyle::default(),
        };
        let piece = crate::engine::wordcraft::plain_piece(&text, look);
        s.wc.focus_block_req = Some(data.put_piece(at, (a, b), piece));
        s.wc.follow(data);
        (doc.notebook.flow_text, s.attrs) = data.flatten_blocks_with_attrs();
        s.prev_text.clone_from(&doc.notebook.flow_text);
        s.attrs_rev = s.attrs_rev.wrapping_add(1);
        s.attrs_dirty = true;
        s.cached_counts_key = (0, 0);
        s.cached_galley.borrow_mut().take();
        doc.notebook.touch();
        doc.dirty = true;
        close = true;
    }
    if close {
        ctx.data_mut(|d| {
            d.remove::<bool>(opened);
            d.remove::<bool>(egui::Id::unique("link window focus"));
        });
    } else {
        s.wc.draft_link = Some((words, address, at, (a, b)));
    }
}

// ------------------------------------------------------------------------------------------
// The page + edit logic
// ------------------------------------------------------------------------------------------

pub(super) fn page(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    tab_idx: usize,
    s: &mut EditorSession,
    edit_id: egui::Id,
    acts: &mut Vec<Act>,
    _inline_hint: Option<(usize, &str)>,
) {
    let _ = edit_id;
    let doc_id_pre = app.open_docs[tab_idx].notebook.id;
    let ac_pre_active = {
        let ac_opts = crate::engine::autocorrect::global_options();
        ac_opts.enabled
            && ui
                .ctx()
                .data(|d| {
                    d.get_temp::<bool>(egui::Id::unique(("text_editor_ac_bar_vis", doc_id_pre)))
                })
                .unwrap_or(false)
    };
    let status_h = 46.0 + if ac_pre_active { 34.0 } else { 0.0 };
    let avail_h = (ui.available_height() - status_h - 8.0).max(80.0);

    // Ensure unified Block-Flow model is hydrated with exact per-character runs before running any action
    {
        let doc = &mut app.open_docs[tab_idx];
        doc.notebook
            .word_data
            .ensure_blocks_with_attrs(&doc.notebook.flow_text, &doc.notebook.flow_attrs);
        if s.wc.active_block_idx >= doc.notebook.word_data.blocks.len() {
            s.wc.active_block_idx = doc.notebook.word_data.blocks.len().saturating_sub(1);
        }
    }

    // ---- apply ALL ribbon / shortcut actions directly on the unified Block-Flow Rich Model
    let mut touched = false;
    let mut told: Option<String> = None;
    {
        use crate::engine::wordcraft::DocBlock;
        let doc = &mut app.open_docs[tab_idx];
        let fb = &mut app.font_book;
        let ctx = ui.ctx().clone();
        let mut acts_taken: Vec<Act> = std::mem::take(acts);
        // While a table is being edited, the buttons above the page are for its cells.
        if let Some(cells) = crate::ui::wordcraft_panels::chosen_cells(&ctx)
            && acts_taken.iter().any(for_cells)
        {
            let of = |b: &DocBlock| matches!(b, DocBlock::Table(t) if t.id == cells.table);
            if let Some(at) = doc.notebook.word_data.blocks.iter().position(of) {
                s.wc.push_block_undo(&doc.notebook.word_data.blocks);
                let def = doc.notebook.flow_meta.default_size_pt;
                for a in acts_taken.extract_if(.., |a| for_cells(a)) {
                    if let Act::Font(id) = a {
                        fb.ensure(&ctx, &BTreeSet::from([id]));
                    }
                    if let DocBlock::Table(t) = &mut doc.notebook.word_data.blocks[at] {
                        let marked = crate::ui::wordcraft_panels::marked_letters(&ctx)
                            .filter(|m| (m.0, (m.1, m.2)) == (t.id, cells.a) && cells.a == cells.b)
                            .map(|m| (m.3, m.4));
                        restyle_cells(t, cells.a, cells.b, &a, def, marked);
                    }
                }
                touched = true;
            }
        }

        for a in acts_taken {
            match &a {
                Act::Undo => {
                    if let Some((prev_blocks, prev_idx)) = s.wc.block_undo.pop_back() {
                        s.wc.block_redo
                            .push((doc.notebook.word_data.blocks.clone(), s.wc.active_block_idx));
                        doc.notebook.word_data.blocks = prev_blocks;
                        s.wc.list_counts.forget();
                        s.wc.cross_sel = None;
                        s.wc.active_block_idx =
                            prev_idx.min(doc.notebook.word_data.blocks.len().saturating_sub(1));
                        touched = true;
                    }
                    continue;
                }
                Act::Redo => {
                    if let Some((next_blocks, next_idx)) = s.wc.block_redo.pop() {
                        s.wc.block_undo.push_back((
                            doc.notebook.word_data.blocks.clone(),
                            s.wc.active_block_idx,
                        ));
                        doc.notebook.word_data.blocks = next_blocks;
                        s.wc.list_counts.forget();
                        s.wc.cross_sel = None;
                        s.wc.active_block_idx =
                            next_idx.min(doc.notebook.word_data.blocks.len().saturating_sub(1));
                        touched = true;
                    }
                    continue;
                }
                Act::Find => {
                    s.find_open = true;
                    s.replace_open = false;
                    continue;
                }
                Act::Replace => {
                    s.find_open = true;
                    s.replace_open = true;
                    continue;
                }
                Act::DeleteCrossSel => {
                    if let Some(cs) = s.wc.cross_sel.take() {
                        s.wc.push_block_undo(&doc.notebook.word_data.blocks);
                        let (nb, nc) = cs.delete_and_merge(&mut doc.notebook.word_data.blocks);
                        s.wc.focus_block_req = Some((nb, nc));
                        touched = true;
                    }
                    continue;
                }
                Act::Copy | Act::Cut => {
                    let blocks = &doc.notebook.word_data.blocks;
                    let at = s.wc.active_block_idx;
                    let chosen = match s.wc.cross_sel {
                        Some(cs) => cs,
                        None => {
                            let Some(DocBlock::Paragraph { text, .. }) = blocks.get(at) else {
                                continue;
                            };
                            let (n, (a, b)) = (char_len(text), s.wc.active_sel);
                            // With nothing marked it is the whole paragraph.
                            let (a, b) = if a < b && b <= n { (a, b) } else { (0, n) };
                            crate::engine::wordcraft::CrossBlockSelection {
                                anchor_block: at,
                                anchor_char: a,
                                focus_block: at,
                                focus_char: b,
                            }
                        }
                    };
                    let piece = chosen.extract(blocks);
                    crate::ui::wordcraft_panels::clip::copy(&ctx, piece, &mut doc.assets);
                    if matches!(a, Act::Cut) {
                        s.wc.push_undo_step(&doc.notebook.word_data.blocks);
                        let to = chosen.delete_and_merge(&mut doc.notebook.word_data.blocks);
                        s.wc.cross_sel = None;
                        s.wc.active_sel = (to.1, to.1);
                        s.wc.focus_block_req = Some(to);
                        touched = true;
                    }
                    continue;
                }
                Act::ShowMarks => {
                    s.wc.show_invisibles = !s.wc.show_invisibles;
                    continue;
                }
                Act::Drawer(drawer) => {
                    s.wc.drawer = *drawer;
                    continue;
                }
                Act::Link => {
                    s.wc.draft_link = link_here(&s.wc, &doc.notebook.word_data.blocks);
                    continue;
                }
                Act::OwnStyle(n) => {
                    let Some(style) = doc.notebook.word_data.own_styles.get(*n).cloned() else {
                        continue;
                    };
                    let marked = marked::parts(&s.wc, &doc.notebook.word_data.blocks);
                    if !marked.is_empty() {
                        s.wc.push_undo_step(&doc.notebook.word_data.blocks);
                    }
                    for (at, ..) in marked {
                        if let DocBlock::Paragraph {
                            text, runs, props, ..
                        } = &mut doc.notebook.word_data.blocks[at]
                        {
                            *runs = encode_runs(&vec![style.look; char_len(text)]);
                            props.clone_from(&style.props);
                            touched = true;
                        }
                    }
                    s.wc.typing_style = Some(style.look);
                    fb.ensure(&ctx, &BTreeSet::from([style.look.font]));
                    continue;
                }
                Act::KeepStyle(name) => {
                    if let Some(DocBlock::Paragraph {
                        text, runs, props, ..
                    }) = doc.notebook.word_data.blocks.get(s.wc.active_block_idx)
                    {
                        let at = s.wc.active_sel.0.min(char_len(text).saturating_sub(1));
                        let style = crate::engine::wordcraft::OwnStyle {
                            name: name.clone(),
                            look: crate::engine::richtext::style_at(runs, at),
                            props: props.clone(),
                        };
                        let kept = &mut doc.notebook.word_data.own_styles;
                        match kept.iter_mut().find(|k| k.name == *name) {
                            Some(old) => *old = style,
                            None => kept.push(style),
                        }
                        touched = true;
                    }
                    continue;
                }
                Act::KeepPart(name) => {
                    let blocks = &doc.notebook.word_data.blocks;
                    let (from, to) = match &s.wc.cross_sel {
                        Some(cs) => (cs.ordered().0.0, cs.ordered().1.0),
                        None => (s.wc.active_block_idx, s.wc.active_block_idx),
                    };
                    let chosen = blocks.get(from..=to.min(blocks.len().saturating_sub(1)));
                    told = super::parts::keep(name, chosen.unwrap_or_default()).err();
                    continue;
                }
                Act::PutPart(n) => {
                    if let Some(piece) = super::parts::all().into_iter().nth(*n) {
                        s.wc.push_block_undo(&doc.notebook.word_data.blocks);
                        for mut b in piece.blocks {
                            b.set_id(doc.notebook.word_data.alloc_id());
                            let at = s.wc.active_block_idx;
                            let words = &mut doc.notebook.word_data;
                            s.wc.active_block_idx = words.insert_block_after(at, b);
                        }
                        touched = true;
                    }
                    continue;
                }
                Act::TextToTable => {
                    let blocks = &doc.notebook.word_data.blocks;
                    let (from, to, text) = match s.wc.cross_sel.take() {
                        Some(cs) => {
                            let ((a, _), (b, _)) = cs.ordered();
                            (a, b, cs.extract_text(blocks))
                        }
                        None => match blocks.get(s.wc.active_block_idx) {
                            Some(DocBlock::Paragraph { text, .. }) => {
                                (s.wc.active_block_idx, s.wc.active_block_idx, text.clone())
                            }
                            _ => continue,
                        },
                    };
                    if text.trim().is_empty() || to >= blocks.len() {
                        continue;
                    }
                    s.wc.push_block_undo(blocks);
                    let id = doc.notebook.word_data.alloc_id();
                    let mut table = crate::engine::wordcraft::DocTable::from_text(id, &text);
                    table.caption.clear();
                    let table = DocBlock::Table(table);
                    doc.notebook.word_data.blocks.splice(from..=to, [table]);
                    s.wc.active_block_idx = from;
                    touched = true;
                    continue;
                }
                Act::DocSpacing(v) => {
                    doc.notebook.flow_meta.line_spacing = *v;
                    touched = true;
                    continue;
                }
                Act::Paper(v) => {
                    doc.notebook.flow_meta.paper = *v;
                    touched = true;
                    continue;
                }
                Act::DefaultFont(v) => {
                    doc.notebook.flow_meta.default_font = *v;
                    touched = true;
                    continue;
                }
                Act::DefaultSize(v) => {
                    doc.notebook.flow_meta.default_size_pt = *v;
                    touched = true;
                    continue;
                }
                Act::Summarize(_)
                | Act::Cards
                | Act::ReadAloud
                | Act::Podcast
                | Act::NewWindow
                | Act::Dictate
                | Act::Save
                | Act::TranslateDoc
                | Act::InsertGridTable(_, _)
                | Act::InsertImage
                | Act::InsertEquation
                | Act::InsertChart
                | Act::InsertSmartArt
                | Act::InsertWordArt
                | Act::InsertFloat(_)
                | Act::InsertFormControl(_)
                | Act::PrintDoc
                | Act::Export(_) => {
                    acts.push(a.clone());
                    continue;
                }
                _ => {}
            }

            let before_blocks = doc.notebook.word_data.blocks.clone();
            let mut changed = true;

            let marked = marked::parts(&s.wc, &doc.notebook.word_data.blocks);
            let several = s.wc.cross_sel.is_some_and(|c| c.spans_multiple_blocks());
            // Lines inside one paragraph are sorted there.
            let lines_inside = matches!(a, Act::SortAlpha(_))
                && matches!(marked[..], [(at, ..)]
                    if matches!(&doc.notebook.word_data.blocks[at],
                        DocBlock::Paragraph { text, .. } if text.contains('\n')));
            if !lines_inside
                && let Some(did) =
                    marked::paragraphs(&mut doc.notebook.word_data.blocks, &marked, &a, &mut s.wc)
            {
                if did {
                    s.wc.push_undo_step(&before_blocks);
                    touched = true;
                }
                // The cursor stays at its letter when the marker before it comes or goes.
                if matches!(
                    a,
                    Act::Bullet | Act::Number | Act::Check | Act::Indent | Act::Outdent
                ) {
                    for (at, ..) in marked {
                        let long = |blocks: &[DocBlock]| match &blocks[at] {
                            DocBlock::Paragraph { text, .. } => char_len(text) as isize,
                            _ => 0,
                        };
                        let by = long(&doc.notebook.word_data.blocks) - long(&before_blocks);
                        if by > 0 && s.wc.cross_sel.is_none() && s.wc.active_sel == (0, 0) {
                            s.wc.focus_block_req = Some((at, by as usize));
                        } else if by != 0 {
                            s.wc.shift(at, by);
                        }
                    }
                }
                continue;
            }
            if matches!(a, Act::NextCase)
                && let Some(&(at, from, to)) = marked.first()
                && let DocBlock::Paragraph { text, .. } = &doc.notebook.word_data.blocks[at]
            {
                let chars: Vec<char> = text.chars().collect();
                let (mut from, mut to) = (from, to);
                if !several && from == to {
                    let inside = |c: &char| c.is_alphanumeric();
                    from = chars[..from]
                        .iter()
                        .rposition(|c| !inside(c))
                        .map_or(0, |i| i + 1);
                    let end = chars[to..].iter().position(|c| !inside(c));
                    to = end.map_or(chars.len(), |i| to + i);
                }
                let words: String = chars[from..to].iter().collect();
                let case = Act::ChangeCase(marked::next_case(&words));
                let mut parts = marked.clone();
                parts[0] = (at, from, to);
                let def = doc.notebook.flow_meta.default_size_pt;
                marked::letters(&mut doc.notebook.word_data.blocks, &parts, &case, def, None);
                s.wc.push_undo_step(&before_blocks);
                touched = true;
                continue;
            }
            let painted = s.wc.format_painter;
            let def = doc.notebook.flow_meta.default_size_pt;
            if several
                && marked::letters(
                    &mut doc.notebook.word_data.blocks,
                    &marked,
                    &a,
                    def,
                    painted,
                )
            {
                match &a {
                    Act::Font(id) => fb.ensure(&ctx, &BTreeSet::from([*id])),
                    Act::FormatPainter => s.wc.format_painter = None,
                    _ => {}
                }
                s.wc.push_undo_step(&before_blocks);
                touched = true;
                continue;
            }

            // Handle document-wide Insert actions first
            if let Act::Insert(t) = &a {
                if t == "\u{1}pagesetup" {
                    app.overlays_ui.page_setup_open = true;
                    continue;
                } else if t == "\u{1}replace_all" {
                    if s.find.is_empty() {
                        continue;
                    }
                    let opts = FindOpts {
                        match_case: s.match_case,
                        whole_word: s.whole_word,
                        regex: s.use_regex,
                    };
                    let mut total_rep = 0usize;
                    let mut touched_paras = 0usize;
                    let mut err_msg: Option<String> = None;
                    for blk in &mut doc.notebook.word_data.blocks {
                        if let DocBlock::Paragraph { text, runs, .. } = blk {
                            let mut pa = decode_runs(runs, char_len(text));
                            let format = s.format_find;
                            match replace_formatted(
                                text, &mut pa, &s.find, &s.replace, opts, format,
                            ) {
                                Ok(n) if n > 0 => {
                                    total_rep += n;
                                    touched_paras += 1;
                                    *runs = encode_runs(&pa);
                                }
                                Ok(_) => {}
                                Err(e) => {
                                    err_msg = Some(e);
                                    break;
                                }
                            }
                        }
                    }
                    let msg = if let Some(e) = err_msg {
                        crate::i18n::fill("Replace failed: {e}", &[&e])
                    } else if total_rep == 0 {
                        crate::i18n::fill("No matches found for \"{}\"", &[&s.find])
                    } else {
                        let p_lbl = if touched_paras == 1 {
                            crate::i18n::say("paragraph")
                        } else {
                            crate::i18n::say("paragraphs")
                        };
                        crate::i18n::fill(
                            "Replaced {total_rep} occurrences across {touched_paras} {p_lbl} (Ctrl+Z to undo)",
                            &[&total_rep, &touched_paras, &p_lbl],
                        )
                    };
                    app.toast_ui.say(msg, None);
                    if total_rep > 0 {
                        s.wc.push_block_undo(&before_blocks);
                        touched = true;
                    }
                    continue;
                } else if t == "\u{1}toc" {
                    let toc = crate::engine::wordcraft::build_toc_with_pages(
                        &doc.notebook.word_data.blocks,
                        &doc.notebook.flow_meta,
                        &doc.notebook.page_setup,
                    );
                    if toc.is_empty() {
                        app.toast_ui.say(
                            "Add headings (Heading 1-3) first, then insert the Table of Contents",
                            None,
                        );
                    } else {
                        s.wc.push_block_undo(&before_blocks);
                        s.wc.active_block_idx = doc
                            .notebook
                            .word_data
                            .upsert_listing(s.wc.active_block_idx, &toc);
                        touched = true;
                    }
                    continue;
                } else if t == "\u{1}tof" {
                    s.wc.push_block_undo(&before_blocks);
                    crate::engine::wordcraft::renumber_captions(&mut doc.notebook.word_data.blocks);
                    let body = crate::engine::wordcraft::build_table_of_figures_with_pages(
                        &doc.notebook.word_data.blocks,
                        &doc.notebook.flow_meta,
                        &doc.notebook.page_setup,
                    );
                    s.wc.active_block_idx = doc
                        .notebook
                        .word_data
                        .upsert_listing(s.wc.active_block_idx, body.trim());
                    touched = true;
                    continue;
                } else if t == "\u{1}bibliography" {
                    let body = crate::engine::wordcraft::format_bibliography(
                        &doc.notebook.word_data.sources,
                        doc.notebook.word_data.citation_style,
                    );
                    if body.trim().is_empty() {
                        s.wc.drawer = crate::engine::wordcraft::WordDrawer::Sources;
                    } else {
                        s.wc.push_block_undo(&before_blocks);
                        s.wc.active_block_idx = doc
                            .notebook
                            .word_data
                            .upsert_listing(s.wc.active_block_idx, body.trim());
                        touched = true;
                    }
                    continue;
                } else if t == "\u{1}replace_one" {
                    let opts = FindOpts {
                        match_case: s.match_case,
                        whole_word: s.whole_word,
                        regex: s.use_regex,
                    };
                    let mut replaced_it = false;
                    for (bi, blk) in doc.notebook.word_data.blocks.iter_mut().enumerate() {
                        if let DocBlock::Paragraph { text, runs, .. } = blk
                            && let Ok(ms) = find_matches(text, &s.find, opts)
                            && let mut pa = decode_runs(runs, char_len(text))
                            && let Some(&(ma, mb)) =
                                ms.iter().find(|m| s.format_find.finds(pa.get(m.0)))
                        {
                            let format = s.format_find;
                            let st = format.applied(pa.get(ma).copied().unwrap_or_default());
                            let with = if s.replace.is_empty() && format.changes() {
                                text.chars().skip(ma).take(mb - ma).collect()
                            } else {
                                s.replace.clone()
                            };
                            replace_range(text, &mut pa, ma, mb, &with, st);
                            *runs = encode_runs(&pa);
                            s.wc.focus_block_req = Some((bi, ma + char_len(&with)));
                            replaced_it = true;
                            break;
                        }
                    }
                    if replaced_it {
                        s.wc.push_block_undo(&before_blocks);
                        touched = true;
                    }
                    continue;
                } else if t == "\u{1}toa" {
                    s.wc.push_block_undo(&before_blocks);
                    let body = listing_body(
                        &doc.notebook,
                        crate::engine::wordcraft::generate_table_of_authorities,
                    );
                    s.wc.active_block_idx = doc
                        .notebook
                        .word_data
                        .upsert_listing(s.wc.active_block_idx, body.trim());
                    touched = true;
                    continue;
                } else if t == "\u{1}index" {
                    s.wc.push_block_undo(&before_blocks);
                    let body =
                        listing_body(&doc.notebook, crate::engine::wordcraft::generate_index_text);
                    s.wc.active_block_idx = doc
                        .notebook
                        .word_data
                        .upsert_listing(s.wc.active_block_idx, body.trim());
                    touched = true;
                    continue;
                } else if t == "\u{1}footnote" || t == "\u{1}endnote" {
                    let end = t == "\u{1}endnote";
                    let words = if end {
                        crate::i18n::say("Endnote text")
                    } else {
                        crate::i18n::say("Footnote text")
                    };
                    let data = &mut doc.notebook.word_data;
                    let is_text =
                        |i: &usize| matches!(data.blocks.get(*i), Some(DocBlock::Paragraph { .. }));
                    // At a table or picture it goes to the text before it.
                    let at =
                        s.wc.active_block_idx
                            .min(data.blocks.len().saturating_sub(1));
                    let near = (0..=at).rev().find(is_text);
                    let Some(near) = near.or_else(|| (at..data.blocks.len()).find(is_text)) else {
                        continue;
                    };
                    let caret = match (&data.blocks[near], near == at) {
                        (DocBlock::Paragraph { text, .. }, own) => {
                            let n = char_len(text);
                            if own { s.wc.active_sel.1.min(n) } else { n }
                        }
                        _ => 0,
                    };
                    let to = data.put_note(near, caret, end, words);
                    s.wc.push_undo_step(&before_blocks);
                    s.wc.cross_sel = None;
                    s.wc.focus_block_req = Some((near, to));
                    touched = true;
                    continue;
                } else if t.contains('\x0C') {
                    s.wc.push_undo_step(&before_blocks);
                    let (at, sel) = (s.wc.active_block_idx, s.wc.active_sel);
                    let new = vec![DocBlock::PageBreak { id: 0 }];
                    let to = doc.notebook.word_data.put_piece(at, sel, new);
                    if matches!(
                        doc.notebook.word_data.blocks.get(to.0),
                        Some(DocBlock::Paragraph { .. })
                    ) {
                        s.wc.focus_block_req = Some(to);
                    } else {
                        s.wc.active_block_idx = to.0;
                    }
                    touched = true;
                    continue;
                }
            }

            if matches!(a, Act::PastePlain) {
                if let Ok(clip) = arboard::Clipboard::new().and_then(|mut c| c.get_text())
                    && !clip.is_empty()
                {
                    s.wc.push_undo_step(&before_blocks);
                    let data = &mut doc.notebook.word_data;
                    let (mut at, mut sel) = (s.wc.active_block_idx, s.wc.active_sel);
                    if let Some(cs) = s.wc.cross_sel.take() {
                        let to = cs.delete_and_merge(&mut data.blocks);
                        (at, sel) = (to.0, (to.1, to.1));
                    }
                    let look = match data.blocks.get(at) {
                        Some(DocBlock::Paragraph { runs, .. }) => {
                            style_at(runs, sel.0.saturating_sub(1))
                        }
                        _ => CharStyle::default(),
                    };
                    let piece = crate::engine::wordcraft::plain_piece(&clip, look);
                    s.wc.focus_block_req = Some(data.put_piece(at, sel, piece));
                    touched = true;
                }
                continue;
            }

            // Ensure active block is a Paragraph before applying character/paragraph edits
            if !matches!(
                doc.notebook.word_data.blocks.get(s.wc.active_block_idx),
                Some(DocBlock::Paragraph { .. })
            ) {
                let id = doc.notebook.word_data.alloc_id();
                s.wc.active_block_idx = doc.notebook.word_data.insert_block_after(
                    s.wc.active_block_idx,
                    DocBlock::Paragraph {
                        id,
                        text: String::new(),
                        runs: Vec::new(),
                        props: Default::default(),
                    },
                );
            }

            if let Some(DocBlock::Paragraph {
                text, runs, props, ..
            }) = doc.notebook.word_data.blocks.get_mut(s.wc.active_block_idx)
            {
                let p_len = char_len(text);
                let mut pa = decode_runs(runs, p_len);
                let (raw_a, raw_b) = (s.wc.active_sel.0.min(p_len), s.wc.active_sel.1.min(p_len));
                let collapsed = raw_a == raw_b;
                let (sa, sb) = if collapsed {
                    (0, p_len)
                } else {
                    (raw_a, raw_b)
                };
                let cur_caret_style =
                    s.wc.typing_style
                        .or_else(|| {
                            pa.get(raw_a.saturating_sub(1).min(p_len.saturating_sub(1)))
                                .copied()
                        })
                        .unwrap_or_default();

                match a.clone() {
                    Act::Toggle(flag) => {
                        let clash = match flag {
                            SUPER => SUB,
                            SUB => SUPER,
                            _ => 0,
                        };
                        if collapsed {
                            let mut st = cur_caret_style;
                            st.flags ^= flag;
                            if st.has(flag) {
                                st.flags &= !clash;
                            }
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            let all = sa < sb && pa[sa..sb].iter().all(|c| c.has(flag));
                            modify_range(&mut pa, sa, sb, |c| {
                                if all {
                                    c.flags &= !flag
                                } else {
                                    c.flags = (c.flags | flag) & !clash
                                }
                            });
                        }
                    }
                    Act::Effect(mask, to) => {
                        // Picking a kind of line below also draws one.
                        let set = |c: &mut CharStyle| {
                            c.fx = (c.fx & !mask) | (to & mask);
                            if mask == crate::engine::richtext::LINE {
                                c.flags |= UNDERLINE;
                            }
                            if mask == crate::engine::richtext::DOUBLE_STRIKE {
                                c.flags = c.flags & !STRIKE | if to == 0 { 0 } else { STRIKE };
                            }
                        };
                        if collapsed {
                            let mut st = cur_caret_style;
                            set(&mut st);
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, set);
                        }
                    }
                    Act::LetterSpacing(v) => {
                        if collapsed {
                            let mut st = cur_caret_style;
                            st.spacing = v;
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, |c| c.spacing = v);
                        }
                    }
                    Act::ChangeCase(m) => change_case(text, sa, sb, m),
                    Act::SortAlpha(asc) => {
                        let sorted = crate::engine::wordcraft::sort_lines_alpha(text, asc);
                        let first_st = pa.first().copied().unwrap_or_default();
                        replace_range(text, &mut pa, 0, p_len, &sorted, first_st);
                    }
                    Act::FormatPainter => {
                        if let Some(painted) = s.wc.format_painter.take() {
                            if collapsed {
                                s.wc.typing_style = Some(painted);
                                changed = false;
                            } else {
                                modify_range(&mut pa, sa, sb, |c| *c = painted);
                            }
                        } else {
                            s.wc.format_painter = Some(cur_caret_style);
                            changed = false;
                        }
                    }
                    Act::ApplyAutoFormat => {
                        if let Some(af) = crate::engine::wordcraft::apply_autoformat_pass(text) {
                            let prev = text.clone();
                            *text = af;
                            sync_attrs(&prev, text, &mut pa, None);
                        } else {
                            changed = false;
                        }
                    }
                    Act::Size(v) => {
                        if collapsed {
                            let mut st = cur_caret_style;
                            st.set_half_points(v);
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, |c| c.set_half_points(v));
                        }
                    }
                    Act::SizeDelta(d) => {
                        let def = doc.notebook.flow_meta.default_size_pt;
                        let bump = |c: &mut CharStyle| {
                            let now = c.half_points(def) as i16;
                            c.set_half_points((now + i16::from(d) * 2).clamp(12, 192) as u16);
                        };
                        if collapsed {
                            let mut st = cur_caret_style;
                            bump(&mut st);
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, bump);
                        }
                    }
                    Act::Font(id) => {
                        let mut w = BTreeSet::new();
                        w.insert(id);
                        fb.ensure(&ctx, &w);
                        if collapsed {
                            let mut st = cur_caret_style;
                            st.font = id;
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, |c| c.font = id);
                        }
                    }
                    Act::Color(c) => {
                        if collapsed {
                            let mut st = cur_caret_style;
                            st.color = c;
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, |x| x.color = c);
                        }
                    }
                    Act::Highlight(c) => {
                        if collapsed {
                            let mut st = cur_caret_style;
                            st.bg = c;
                            s.wc.typing_style = Some(st);
                            changed = false;
                        } else {
                            modify_range(&mut pa, sa, sb, |x| x.bg = c);
                        }
                    }
                    Act::ClearFormat => {
                        if collapsed {
                            s.wc.typing_style = Some(CharStyle::default());
                            modify_range(&mut pa, 0, p_len, |x| *x = CharStyle::default());
                        } else {
                            modify_range(&mut pa, sa, sb, |x| *x = CharStyle::default());
                        }
                        props.heading_level = 0;
                        props.quote_bar = false;
                    }
                    Act::DropCap if p_len > 0 => {
                        modify_range(&mut pa, 0, 1, |c| {
                            c.size_pt = 36;
                            c.flags |= BOLD;
                        });
                    }
                    Act::Insert(t) => {
                        let pos = raw_b.min(p_len);
                        let st = pa.get(pos.saturating_sub(1)).copied().unwrap_or_default();
                        replace_range(text, &mut pa, raw_a.min(p_len), pos, &t, st);
                        let end = raw_a.min(p_len) + char_len(&t);
                        s.wc.active_sel = (end, end);
                    }
                    _ => {
                        changed = false;
                    }
                }

                if changed {
                    *runs = encode_runs(&pa);
                }
            }

            if changed {
                s.wc.push_block_undo(&before_blocks);
                touched = true;
            }
        }

        let first = !s.wc.list_counts.is_known()
            || !s.wc.comment_places.knows(&doc.notebook.word_data.comments);
        if touched || first {
            s.wc.follow(&mut doc.notebook.word_data);
        }
        if touched {
            let (ft, fa) = doc.notebook.word_data.flatten_blocks_with_attrs();
            doc.notebook.flow_text = ft;
            s.attrs = fa;
            s.prev_text.clone_from(&doc.notebook.flow_text);
            s.attrs_rev = s.attrs_rev.wrapping_add(1);
            s.attrs_dirty = true;
            s.cached_counts_key = (0, 0);
            s.cached_galley.borrow_mut().take();
            doc.notebook.touch();
            doc.dirty = true;
        }
    }
    if let Some(told) = told {
        app.notify(&told);
    }
    link_window(ui.ctx(), &mut app.open_docs[tab_idx], s);
    {
        let nb = &app.open_docs[tab_idx].notebook;
        let own = match nb.word_data.blocks.get(s.wc.active_block_idx) {
            Some(crate::engine::wordcraft::DocBlock::Paragraph { props, .. }) => props.align,
            _ => None,
        };
        s.now_align = own.unwrap_or(nb.flow_meta.align);
    }

    // ---- paper
    let nb = &mut app.open_docs[tab_idx].notebook;
    if nb.word_data.track_changes
        && (nb.word_data.baseline_text.is_none()
            || (nb.word_data.baseline_blocks.is_empty()
                && nb.word_data.baseline_text.as_deref() == Some(&nb.flow_text)))
    {
        nb.word_data.start_tracking();
    }
    // Mouse Ctrl+Wheel & trackpad pinch zoom directly in Text Documents (+ Ctrl+0 reset)
    let (zd, ctrl_down, wheel_y, hover_pos, reset_zoom) = ui.ctx().input(|i| {
        let sd = if i.smooth_scroll_delta != Vec2::ZERO {
            i.smooth_scroll_delta.y
        } else {
            0.0
        };
        let ctrl = i.modifiers.ctrl || i.modifiers.command;
        (
            i.zoom_delta(),
            ctrl,
            sd,
            i.pointer.hover_pos(),
            ctrl && i.key_pressed(Key::Num0),
        )
    });
    let over_text_doc = hover_pos.is_some_and(|p| ui.max_rect().contains(p));
    if reset_zoom {
        s.zoom = 1.0;
    } else if over_text_doc && (zd != 1.0 || (ctrl_down && wheel_y.abs() > 0.1)) {
        let factor = if zd != 1.0 {
            zd
        } else {
            (1.0_f32 + wheel_y * 0.0025_f32).clamp(0.85_f32, 1.18_f32)
        };
        s.zoom = (s.zoom * factor).clamp(0.5, 2.0);
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    let meta = app.open_docs[tab_idx].notebook.flow_meta;
    let (paper, ink) = paper_colors(meta.paper);
    let z = s.zoom;
    let scroll_id = egui::Id::unique(("text_editor_scroll", app.open_docs[tab_idx].notebook.id));
    let scroll_prog_id = scroll_id.with("progress");
    let scroll_top_req_id = scroll_id.with("scroll_top");
    let prev_prog = ui
        .ctx()
        .data(|d| d.get_temp::<(f32, bool)>(scroll_prog_id))
        .unwrap_or((0.0, false));
    // Thin 2 pt accent reading progress bar pinned above the paper (0 repaints at rest).
    let (prog_bar_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
    crate::ui::motion::paint_scroll_progress(ui.painter(), prog_bar_r, prev_prog.0, accent_color());

    let show_nav = s.wc.show_nav_pane && !s.wc.focus_mode && ui.available_width() > 680.0;
    let show_drawer = s.wc.drawer != crate::engine::wordcraft::WordDrawer::None
        && !s.wc.focus_mode
        && ui.available_width() > 740.0;
    // Pane widths with their frames and gaps, so the right pane is never pushed off the window.
    let gap = 8.0 + 2.0 * ui.spacing().item_spacing.x;
    let center_w = (ui.available_width()
        - if show_nav { 242.0 + gap } else { 0.0 }
        - if show_drawer { 302.0 + gap } else { 0.0 })
    .max(300.0);
    let mut drawer_insert: Option<String> = None;
    let mut drawer_replace_doc: Option<Vec<crate::engine::wordcraft::DocBlock>> = None;
    let mut nav_block: Option<usize> = None;
    let mut nav_jump: Option<(usize, usize)> = None;
    let mut close_nav = false;
    let mut est_total_pages: usize = 1;

    let scroll_out = ui
        .horizontal_top(|ui| {
            if show_nav {
                // The panes are columns: without this their rows would run on sideways.
                ui.vertical(|ui| {
                    crate::ui::wordcraft_panels::show_nav_pane(
                        ui,
                        &app.open_docs[tab_idx].notebook.flow_text,
                        &s.attrs,
                        &app.open_docs[tab_idx].notebook.word_data,
                        avail_h,
                        &mut nav_block,
                        &mut nav_jump,
                        &mut close_nav,
                    )
                });
                ui.add_space(8.0);
            }

            let center_scroll = ui
                .allocate_ui_with_layout(
                    Vec2::new(center_w, (avail_h - 6.0).max(120.0)),
                    egui::Layout::top_down(Align::Center),
                    |ui| {
                        let area = ScrollArea::vertical()
                            .id_salt(scroll_id)
                            .auto_shrink([false, false]);
                        crate::ui::floating::scroll(ui, area, |ui| {
                            if ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(scroll_top_req_id))
                                .unwrap_or(false)
                            {
                                ui.ctx()
                                    .data_mut(|d| d.insert_temp(scroll_top_req_id, false));
                                ui.scroll_to_rect(
                                    egui::Rect::from_min_size(ui.min_rect().min, Vec2::splat(1.0)),
                                    Some(Align::TOP),
                                );
                            }
                            ui.vertical_centered(|ui| {
                                let setup = app.open_docs[tab_idx].notebook.page_setup.clone();
                                let (paper_w_mm, paper_h_mm) = setup.paper_mm();
                                let mm_px = 96.0 / 25.4 * z;
                                let web_or_draft = matches!(
                                    s.wc.view_mode,
                                    crate::engine::wordcraft::DocViewMode::WebLayout
                                        | crate::engine::wordcraft::DocViewMode::Draft
                                );
                                let page_w = if web_or_draft {
                                    (ui.available_width() - 24.0).max(320.0)
                                } else {
                                    (paper_w_mm * mm_px)
                                        .min(ui.available_width() - 20.0)
                                        .max(320.0)
                                };
                                let mg = setup.safe_margins_mm();
                                let m_of =
                                    |mm: f32| ((mm * mm_px) as i32).clamp(12, i8::MAX as i32) as i8;
                                let (m_top, m_right, m_bottom, m_left) = if web_or_draft {
                                    (20i8, 24i8, 20i8, 24i8)
                                } else {
                                    (m_of(mg[0]), m_of(mg[1]), m_of(mg[2]), m_of(mg[3]))
                                };
                                let doc_id_cur = app.open_docs[tab_idx].notebook.id;
                                if s.wc.show_ruler
                                    && !s.wc.focus_mode
                                    && !web_or_draft
                                    && s.wc.view_mode
                                        != crate::engine::wordcraft::DocViewMode::Outline
                                {
                                    let doc_r = &mut app.open_docs[tab_idx];
                                    let active_pp = match doc_r
                                        .notebook
                                        .word_data
                                        .blocks
                                        .get_mut(s.wc.active_block_idx)
                                    {
                                        Some(crate::engine::wordcraft::DocBlock::Paragraph {
                                            props,
                                            ..
                                        }) => Some(props),
                                        _ => None,
                                    };
                                    if crate::ui::wordcraft_panels::paint_ruler(
                                        ui,
                                        page_w,
                                        &mut doc_r.notebook.page_setup,
                                        active_pp,
                                        m_left as f32,
                                        m_right as f32,
                                        paper_w_mm,
                                    ) {
                                        doc_r.dirty = true;
                                    }
                                    ui.add_space(4.0);
                                }
                                if s.wc.split_pane && !s.wc.focus_mode {
                                    Frame::new()
                                        .fill(fill_soft())
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::same(12))
                                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                                        .show(ui, |ui| {
                                            ui.set_width((page_w - 24.0).max(240.0));
                                            ui.horizontal(|ui| {
                                                crate::ui::widgets::all_caps_label(
                                                    ui,
                                                    "SPLIT REFERENCE PANE",
                                                    10.0,
                                                    text_muted(),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if crate::ui::widgets::tool_chip(
                                                            ui,
                                                            "Close Split",
                                                            false,
                                                        )
                                                        .clicked()
                                                        {
                                                            s.wc.split_pane = false;
                                                        }
                                                    },
                                                );
                                            });
                                            ScrollArea::vertical()
                                                .id_salt(("wc_split_ref", doc_id_cur))
                                                .max_height(136.0)
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(
                                                            &app.open_docs[tab_idx]
                                                                .notebook
                                                                .flow_text,
                                                        )
                                                        .size(12.0)
                                                        .color(text_secondary()),
                                                    );
                                                });
                                        });
                                    ui.add_space(8.0);
                                }
                                let is_outline_mode = s.wc.view_mode
                                    == crate::engine::wordcraft::DocViewMode::Outline;
                                let setup_live = app.open_docs[tab_idx].notebook.page_setup.clone();
                                let doc = &mut app.open_docs[tab_idx];
                                doc.notebook.word_data.ensure_blocks_with_attrs(
                                    &doc.notebook.flow_text,
                                    &doc.notebook.flow_attrs,
                                );
                                let blk_dirty = if is_outline_mode {
                                    est_total_pages = 1;
                                    crate::ui::wordcraft_panels::show_outline_view(
                                        ui,
                                        &mut doc.notebook.word_data,
                                        &mut s.wc,
                                    )
                                } else {
                                    let find_q = if s.find_open { s.find.as_str() } else { "" };
                                    let (d, pages_n) =
                                        crate::ui::wordcraft_panels::show_block_flow_document(
                                            ui,
                                            doc_id_cur,
                                            &doc.notebook.title,
                                            doc.notebook.language.as_deref(),
                                            &app.font_book,
                                            &meta,
                                            &setup_live,
                                            &mut doc.notebook.word_data,
                                            &mut doc.assets,
                                            &mut s.wc,
                                            find_q,
                                            s.match_case,
                                            paper,
                                            ink,
                                            page_w,
                                            paper_h_mm * mm_px,
                                            (m_top, m_right, m_bottom, m_left),
                                            z,
                                            web_or_draft,
                                        );
                                    est_total_pages = pages_n;
                                    d
                                };
                                if blk_dirty {
                                    s.wc.follow(&mut doc.notebook.word_data);
                                    let (flat, fa) =
                                        doc.notebook.word_data.flatten_blocks_with_attrs();
                                    doc.notebook.flow_text = flat;
                                    s.attrs = fa;
                                    s.prev_text.clone_from(&doc.notebook.flow_text);
                                    s.attrs_rev = s.attrs_rev.wrapping_add(1);
                                    s.attrs_dirty = true;
                                    s.cached_counts_key = (0, 0);
                                    s.cached_galley.borrow_mut().take();
                                    doc.notebook.touch();
                                    doc.dirty = true;
                                }
                            });

                            if !app.text_summary_output.is_empty() {
                                ui.add_space(12.0);
                                Frame::new()
                                    .fill(card_fill())
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(16))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(crate::i18n::say("Summary"))
                                                    .strong()
                                                    .color(accent_ink()),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if crate::ui::widgets::tool_chip(
                                                        ui, "Dismiss", false,
                                                    )
                                                    .clicked()
                                                    {
                                                        app.text_summary_output.clear();
                                                    }
                                                },
                                            );
                                        });
                                        ui.label(&app.text_summary_output);
                                    });
                            }
                        })
                    },
                )
                .inner;
            crate::ui::magic_ui::paint_progressive_blur(
                ui.painter(),
                center_scroll.inner_rect,
                crate::ui::magic_ui::BlurEdge::Top,
                bg_canvas_backdrop(),
                14.0,
            );

            if show_drawer {
                ui.add_space(8.0);
                let sel_excerpt = {
                    if let Some(crate::engine::wordcraft::DocBlock::Paragraph { text, .. }) = app
                        .open_docs[tab_idx]
                        .notebook
                        .word_data
                        .blocks
                        .get(s.wc.active_block_idx)
                    {
                        let (a, b) = s.wc.active_sel;
                        if a < b {
                            text.chars()
                                .skip(a)
                                .take((b - a).min(80))
                                .collect::<String>()
                        } else {
                            text.chars().take(60).collect::<String>()
                        }
                    } else {
                        String::new()
                    }
                };
                let author_name = app
                    .account_ui
                    .account
                    .as_ref()
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| crate::i18n::say("Author").to_owned());
                let doc_title = app.open_docs[tab_idx].notebook.title.clone();
                let paper_rgb = [paper.r(), paper.g(), paper.b()];
                let doc_ref = &mut app.open_docs[tab_idx];
                if ui
                    .vertical(|ui| {
                        crate::ui::wordcraft_panels::show_word_drawer(
                            ui,
                            &doc_title,
                            &author_name,
                            &doc_ref.notebook.flow_text,
                            &s.attrs,
                            paper_rgb,
                            s.last_caret,
                            &sel_excerpt,
                            avail_h,
                            &mut doc_ref.notebook.word_data,
                            &mut s.wc,
                            &mut drawer_insert,
                            &mut drawer_replace_doc,
                        )
                    })
                    .inner
                {
                    doc_ref.notebook.touch();
                    doc_ref.dirty = true;
                }
            }
            center_scroll
        })
        .inner;

    if close_nav {
        s.wc.show_nav_pane = false;
    }
    if let Some(bi) = nav_block {
        s.wc.active_block_idx = bi;
    }
    if let Some((ja, _)) = nav_jump.or_else(|| s.jump.take()) {
        // Map global character offset -> exact (block_idx, local_char_offset) for Find Next/Prev & Bookmark jumps!
        if let Some(hit) = app.open_docs[tab_idx].notebook.word_data.block_at_char(ja) {
            s.wc.focus_block_req = Some(hit);
        }
    }
    if let Some(ins) = drawer_insert {
        acts.push(Act::Insert(ins));
    }
    if let Some(full_new) = drawer_replace_doc {
        let doc = &mut app.open_docs[tab_idx];
        s.wc.push_undo_step(&doc.notebook.word_data.blocks);
        doc.notebook.word_data.blocks = full_new;
        // Pictures of a second version come with it.
        if let Some(file) = &s.wc.compare_file {
            let mut theirs = file.1.clone();
            for b in &doc.notebook.word_data.blocks {
                if let crate::engine::wordcraft::DocBlock::Image { asset_key, .. } = b
                    && let Some(bytes) = theirs.files.materialize_lazy(asset_key)
                {
                    doc.assets.files.insert(asset_key.clone(), bytes.to_vec());
                }
            }
        }
        let last = doc.notebook.word_data.blocks.len().saturating_sub(1);
        s.wc.active_block_idx = s.wc.active_block_idx.min(last);
        s.wc.cross_sel = None;
        s.wc.active_sel = (0, 0);
        s.wc.list_counts.forget();
        (doc.notebook.flow_text, s.attrs) = doc.notebook.word_data.flatten_blocks_with_attrs();
        s.prev_text.clone_from(&doc.notebook.flow_text);
        s.attrs_rev = s.attrs_rev.wrapping_add(1);
        s.attrs_dirty = true;
        s.cached_counts_key = (0, 0);
        s.cached_galley.borrow_mut().take();
        doc.notebook.touch();
        doc.dirty = true;
    }
    let max_scroll = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
    let prog = if max_scroll > 1.0 {
        (scroll_out.state.clamped_offset().y / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let show_back_to_top =
        scroll_out.state.clamped_offset().y > scroll_out.inner_rect.height() * 1.5;
    ui.ctx()
        .data_mut(|d| d.insert_temp(scroll_prog_id, (prog, show_back_to_top)));
    if show_back_to_top {
        let btn_rect = egui::Rect::from_min_size(
            egui::pos2(
                scroll_out.inner_rect.right() - 116.0,
                scroll_out.inner_rect.bottom() - 40.0,
            ),
            Vec2::new(104.0, 28.0),
        );
        egui::Area::new(scroll_id.with("back_to_top"))
            .order(egui::Order::Foreground)
            .fixed_pos(btn_rect.min)
            .show(ui.ctx(), |ui| {
                crate::ui::surfaces::frame(
                    ui,
                    16,
                    crate::ui::surfaces::Elevation::Pill,
                    Margin::symmetric(8, 4),
                    |ui| {
                        if ui
                            .small_button(crate::i18n::say("Top"))
                            .tip("Back to top")
                            .clicked()
                        {
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(scroll_top_req_id, true));
                        }
                    },
                );
            });
    }

    // ---- status bar: Word-exact 26px bar with Kokonut dynamic_text word count & Read Mode toggle
    let doc_id_status = app.open_docs[tab_idx].notebook.id;
    let (mut c, graphemes, dir) = s.counts_cached(&app.open_docs[tab_idx].notebook.flow_text);
    // As in Word, what is written in tables counts.
    let cells = &app.open_docs[tab_idx].notebook.word_data;
    c.words += cells.table_words();
    {
        use crate::engine::autocorrect::AutocorrectPipeline;
        thread_local! {
            static DOC_AUTOCORRECT: std::cell::RefCell<(AutocorrectPipeline, (uuid::Uuid, u64, crate::engine::autocorrect::CheckOptions), Vec<crate::engine::autocorrect::TextFix>)> =
                std::cell::RefCell::new((AutocorrectPipeline::default(), (uuid::Uuid::nil(), 0, crate::engine::autocorrect::CheckOptions::default()), Vec::new()));
        }
        let ac_opts = crate::engine::autocorrect::global_options()
            .for_document(app.open_docs[tab_idx].notebook.language.as_deref());
        if !ac_opts.enabled {
            let ac_vis_id = egui::Id::unique(("text_editor_ac_bar_vis", doc_id_status));
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(ac_vis_id))
                .unwrap_or(false)
            {
                ui.ctx().data_mut(|d| d.insert_temp(ac_vis_id, false));
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            }
        }
        if ac_opts.enabled {
            let fp = AutocorrectPipeline::fingerprint(&app.open_docs[tab_idx].notebook.flow_text);
            let key = (doc_id_status, fp, ac_opts);
            let fixes = DOC_AUTOCORRECT.with(|cell| {
                let mut g = cell.borrow_mut();
                if g.1 != key {
                    g.0.options = ac_opts;
                    let nb = &app.open_docs[tab_idx].notebook;
                    g.2 = g.0.check(&nb.flow_text);
                    // Generated listings are laid out with extra spaces on purpose.
                    g.2.retain(|f| {
                        let at = nb.flow_text.get(..f.range.start).map_or(0, char_len);
                        nb.word_data.block_at_char(at).is_none_or(|(bi, _)| {
                            !matches!(&nb.word_data.blocks[bi],
                                crate::engine::wordcraft::DocBlock::Paragraph { text, .. }
                                    if crate::engine::wordcraft::WordDocumentData::is_listing(text))
                        })
                    });
                    g.1 = key;
                }
                g.2.clone()
            });
            let has_fixes = !fixes.is_empty();
            let ac_vis_id = egui::Id::unique(("text_editor_ac_bar_vis", doc_id_status));
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(ac_vis_id))
                .unwrap_or(false)
                != has_fixes
            {
                ui.ctx().data_mut(|d| d.insert_temp(ac_vis_id, has_fixes));
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            }
            if has_fixes {
                egui::ScrollArea::horizontal()
                    .id_salt(("ac_bar_scroll", doc_id_status))
                    .max_height(28.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "Autocorrect ({})",
                                    &[&fixes.len()],
                                ))
                                .size(11.5)
                                .strong()
                                .color(accent_ink()),
                            );
                            let mut chosen: &[crate::engine::autocorrect::TextFix] = &[];
                            if fixes.len() > 1
                                && crate::ui::widgets::tool_chip(ui, "Fix All", true).clicked()
                            {
                                chosen = &fixes;
                            }
                            for fix in fixes.iter().take(3) {
                                let label = if fix.original.trim().is_empty() {
                                    // Spacing fixes have nothing visible to show.
                                    fix.reason.to_owned()
                                } else {
                                    format!("{} \u{2192} {}", fix.original, fix.replacement)
                                };
                                if crate::ui::widgets::tool_chip(ui, &label, false)
                                    .tip(format!(
                                        "{}: {}",
                                        crate::i18n::say(fix.category.label()),
                                        fix.reason
                                    ))
                                    .clicked()
                                {
                                    chosen = std::slice::from_ref(fix);
                                }
                            }
                            if !chosen.is_empty() {
                                let doc = &mut app.open_docs[tab_idx];
                                s.wc.push_block_undo(&doc.notebook.word_data.blocks);
                                let edits: Vec<_> = chosen
                                    .iter()
                                    .map(|f| {
                                        (
                                            f.range.clone(),
                                            f.original.as_str(),
                                            f.replacement.as_str(),
                                        )
                                    })
                                    .collect();
                                doc.notebook
                                    .word_data
                                    .apply_text_fixes(&doc.notebook.flow_text, &edits);
                                let (text, attrs) =
                                    doc.notebook.word_data.flatten_blocks_with_attrs();
                                doc.notebook.flow_attrs = encode_runs(&attrs);
                                doc.notebook.flow_text = text;
                                s.attrs = attrs;
                                s.prev_text.clone_from(&doc.notebook.flow_text);
                                s.attrs_dirty = true;
                                s.attrs_rev = s.attrs_rev.wrapping_add(1);
                                s.cached_counts_key = (0, 0);
                                s.cached_galley.borrow_mut().take();
                                doc.notebook.touch();
                                doc.dirty = true;
                            }
                        });
                    });
                ui.add_space(2.0);
            }
        }
    }
    let blk_cnt = app.open_docs[tab_idx]
        .notebook
        .word_data
        .blocks
        .len()
        .max(1);
    ui.add_space(4.0);
    // Word-style status bar: flat on the canvas, one hairline above it.
    let bar = ui.available_rect_before_wrap();
    ui.painter().hline(
        bar.x_range(),
        bar.top(),
        Stroke::new(1.0_f32, border_subtle()),
    );
    Frame::new()
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
    let status_total_w = ui.available_width();
    let right_lane_w = 384.0_f32.min((status_total_w * 0.52).max(160.0));
    let left_lane_w = (status_total_w - right_lane_w - 10.0).max(80.0);
    // One height for both lanes, tall enough for the zoom slider, keeps them level.
    let lane_h = ui.spacing().interact_size.y;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.allocate_ui_with_layout(Vec2::new(left_lane_w, lane_h), egui::Layout::left_to_right(Align::Center), |ui| {
                // Keep the lane at full width so the view and zoom controls sit at the right edge.
                // The full height keeps the text level with the controls on the right.
                ui.set_min_size(Vec2::new(left_lane_w, lane_h));
                let words_lbl = if c.words == 1 { crate::i18n::say("word") } else { crate::i18n::say("words") };
                let dir_tag = match dir { notesys_text::BaseDirection::Ltr => "LTR", notesys_text::BaseDirection::Rtl => "RTL" };
                let tc_tag = if app.open_docs[tab_idx].notebook.word_data.track_changes { crate::i18n::say("  \u{b7}  Track Changes: On") } else { "" };
                let cur_page = ((s.wc.active_block_idx.saturating_mul(est_total_pages)) / blk_cnt.max(1))
                    .min(est_total_pages.saturating_sub(1))
                    + 1;
                let line = if left_lane_w < 540.0 {
                    crate::i18n::fill("Page {cur_page} of {est_total_pages}    {} {words_lbl}{tc_tag}", &[&cur_page, &est_total_pages, &c.words, &words_lbl, &tc_tag])
                } else {
                    crate::i18n::fill("Page {cur_page} of {est_total_pages}    {} {words_lbl}  ·  {} chars  ·  {}  ·  {dir_tag}{tc_tag}", &[&cur_page, &est_total_pages, &c.words, &words_lbl, &graphemes, &(reading_time_label(c.reading_minutes)), &dir_tag, &tc_tag])
                };
                ui.add(egui::Label::new(RichText::new(line).size(11.5).color(text_secondary())).truncate());
                if app.ocr_ui.coordinator.is_busy() || app.saver.any_busy() {
                    ui.add_space(6.0);
                    crate::ui::nsm::status_ticker(ui, egui::Id::unique(("notesys_text_status_loading", doc_id_status)), &[crate::i18n::say("Syncing..."), crate::i18n::say("Indexing...")], false);
                }
        });
        ui.allocate_ui_with_layout(Vec2::new(right_lane_w, lane_h), egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if super::ribbon::word_chip(ui, "+", false).tip("Zoom in").clicked() {
                s.zoom = (s.zoom + 0.1).clamp(0.5, 2.0);
            }
            let mut zoom_str = crate::ui::kit_widgets::StackStr::<16>::new();
            let _ = core::fmt::Write::write_fmt(&mut zoom_str, format_args!("{:.0}%", s.zoom * 100.0));
            let z_resp = ui.add(crate::ui::widgets::LiquidSlider::new(&mut s.zoom, 0.5..=2.0).show_value(false).width(72.0).text(zoom_str.as_str()));
            if z_resp.double_clicked() { s.zoom = 1.0; }
            if super::ribbon::word_chip(ui, "-", false).tip("Zoom out").clicked() {
                s.zoom = (s.zoom - 0.1).clamp(0.5, 2.0);
            }
            let copy_id = egui::Id::unique("text_editor_copy_btn");
            let now_t = ui.ctx().input(|i| i.time);
            let copied_until = ui.ctx().data(|d| d.get_temp::<f64>(copy_id)).unwrap_or(0.0);
            let copied_active = now_t < copied_until;
            if copied_active {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(32));
            }
            let (cp_r, cp_resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            crate::ui::live_icons::paint(ui, copy_id, cp_r, if copied_active { "check" } else { "copy" }, if copied_active { accent_ink() } else { text_secondary() });
            if cp_resp.tip("Copy document text").clicked() {
                ui.ctx().copy_text(app.open_docs[tab_idx].notebook.flow_text.clone());
                ui.ctx().data_mut(|d| d.insert_temp(copy_id, now_t + 1.5));
                app.notify("Copied document text to clipboard");
            }
            if right_lane_w >= 280.0 {
                use crate::engine::wordcraft::DocViewMode;
                for (lbl, vm) in [("Web", DocViewMode::WebLayout), (crate::i18n::say("Print"), DocViewMode::PrintLayout), (crate::i18n::say("Read"), DocViewMode::ReadMode)] {
                    if super::ribbon::word_chip(ui, lbl, s.wc.view_mode == vm).clicked() {
                        s.wc.view_mode = vm;
                    }
                }
                if super::ribbon::word_chip(ui, crate::i18n::say("Focus"), s.wc.focus_mode).clicked() {
                    s.wc.focus_mode = !s.wc.focus_mode;
                }
            }
        });
    });
        });
}

/// Text of a generated listing, built without the lines of the copy already in the document.
fn listing_body(nb: &crate::model::document::Notebook, generate: fn(&str) -> String) -> String {
    let body = generate(&nb.flow_text);
    let header = body.trim().lines().next().unwrap_or_default();
    generate(&nb.word_data.text_without_listing(&nb.flow_text, header))
}

/// Whether a button above the page also works on the cells of a table.
fn for_cells(a: &Act) -> bool {
    matches!(
        a,
        Act::Toggle(BOLD | ITALIC | UNDERLINE | STRIKE)
            | Act::Size(_)
            | Act::SizeDelta(_)
            | Act::Font(_)
            | Act::Color(_)
            | Act::Highlight(_)
            | Act::ClearFormat
            | Act::Align(_)
    )
}

fn restyle_cells(
    t: &mut crate::engine::wordcraft::DocTable,
    a: (usize, usize),
    b: (usize, usize),
    act: &Act,
    default_pt: u8,
    marked: Option<(usize, usize)>,
) {
    if let Some((from, to)) = marked
        && !matches!(act, Act::Align(_))
    {
        let mut letters = t.cell_letters(a.0, a.1);
        let to = to.min(letters.len());
        if from < to {
            let part = &mut letters[from..to];
            let all = matches!(act, Act::Toggle(f) if part.iter().all(|s| s.has(*f)));
            for s in part {
                match *act {
                    Act::Toggle(flag) if all => s.flags &= !flag,
                    Act::Toggle(flag) => s.flags |= flag,
                    Act::Size(v) => s.set_half_points(v),
                    Act::SizeDelta(d) => {
                        let now = s.half_points(default_pt.saturating_sub(1).max(7)) as i16;
                        s.set_half_points((now + i16::from(d) * 2).clamp(12, 192) as u16);
                    }
                    Act::Font(id) => s.font = id,
                    Act::Color(c) => s.color = c,
                    Act::Highlight(c) => s.bg = c,
                    Act::ClearFormat => *s = Default::default(),
                    _ => {}
                }
            }
            t.set_cell_letters(a.0, a.1, &letters);
            return;
        }
    }
    let mut all = true;
    if let Act::Toggle(flag) = act {
        t.restyle(a, b, |l| all &= l.style.has(*flag));
    }
    t.restyle(a, b, |l| match *act {
        Act::Toggle(flag) if all => l.style.flags &= !flag,
        Act::Toggle(flag) => l.style.flags |= flag,
        Act::Size(v) => l.style.set_half_points(v),
        Act::SizeDelta(d) => {
            let now = l.style.half_points(default_pt.saturating_sub(1).max(7)) as i16;
            l.style
                .set_half_points((now + i16::from(d) * 2).clamp(12, 192) as u16);
        }
        Act::Font(id) => l.style.font = id,
        Act::Color(c) => l.style.color = c,
        Act::Highlight(c) => l.fill = c,
        Act::ClearFormat => *l = Default::default(),
        Act::Align(n) => l.align = n.min(2),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::wordcraft::{DocBlock, WordCraftState};

    #[test]
    fn a_link_is_made_of_words_and_an_address() {
        let made = |w, a| link_text(w, a);
        assert_eq!(
            made("x", "a.ch/b (1)").unwrap(),
            "[x](https://a.ch/b%20%281%29)"
        );
        assert_eq!(
            made(" ", "me@a.ch").unwrap(),
            "[mailto:me@a.ch](mailto:me@a.ch)"
        );
        assert_eq!((made("x", " "), made("x", "file://c/a")), (None, None));
        let text = "see [here](https://a.ch) now".to_owned();
        let block = DocBlock::Paragraph {
            id: 1,
            text,
            runs: Vec::new(),
            props: Default::default(),
        };
        let mut wc = WordCraftState::default();
        wc.active_sel = (6, 6);
        let got = link_here(&wc, std::slice::from_ref(&block)).unwrap();
        assert_eq!(got, ("here".into(), "https://a.ch".into(), 0, (4, 24)));
        wc.active_sel = (0, 3);
        assert_eq!(link_here(&wc, &[block]).unwrap().0, "see");
    }
}
