//! A selection over several paragraphs by keyboard: Shift with the arrows, Ctrl+A, copy, cut, and
//! typing over it. Every paragraph is a text field of its own, so nobody else does this.

use egui::text::{CCursor, CCursorRange};
use egui::{Context, Event, Id, Key, Modifiers, Pos2, Ui, vec2};

use super::clip;
use crate::engine::richtext::{char_len, style_at};
use crate::engine::wordcraft::{CrossBlockSelection, DocBlock, WordCraftState, WordDocumentData};
use crate::model::archive::NotebookAssets;

/// Where the moving end of the selection goes next. Where a line ends is only known while its
/// paragraph is drawn, so the wish waits for that.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wish {
    Step(Key),
    /// The paragraph has no more lines on this side.
    Leave(Key, f32),
    /// Into a paragraph from above or below, at this distance from the left.
    Enter {
        x: f32,
        from_above: bool,
    },
}

fn wish_id() -> Id {
    Id::unique("selection over paragraphs")
}

fn wish(ctx: &Context, wish: Option<Wish>) {
    ctx.data_mut(|d| d.insert_temp(wish_id(), wish));
}

fn wished(ctx: &Context) -> Option<Wish> {
    ctx.data(|d| d.get_temp(wish_id())).flatten()
}

fn over_several(wc: &WordCraftState) -> Option<CrossBlockSelection> {
    wc.cross_sel.filter(|c| c.spans_multiple_blocks())
}

fn length(blocks: &[DocBlock], at: usize) -> Option<usize> {
    match blocks.get(at)? {
        DocBlock::Paragraph { text, .. } => Some(char_len(text)),
        _ => None,
    }
}

/// The next paragraph on this side. Tables and pictures in between are part of the selection.
fn next_text(blocks: &[DocBlock], from: usize, down: bool) -> Option<usize> {
    let is_text = |i: &usize| length(blocks, *i).is_some();
    if down {
        (from + 1..blocks.len()).find(is_text)
    } else {
        (0..from.min(blocks.len())).rev().find(is_text)
    }
}

const STEPS: [Key; 6] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Home,
    Key::End,
];

/// Before the paragraphs are drawn. Returns whether the text changed.
pub fn before(
    ctx: &Context,
    wc: &mut WordCraftState,
    data: &mut WordDocumentData,
    assets: &mut NotebookAssets,
    field: impl Fn(u32) -> Id,
    read_only: bool,
) -> bool {
    let blocks = &mut data.blocks;
    let writing = (blocks.get(wc.active_block_idx))
        .is_some_and(|b| ctx.memory(|m| m.has_focus(field(b.id()))));
    if !writing {
        return false;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
        let first = next_text(blocks, 0, true).filter(|_| length(blocks, 0).is_none());
        let first = first.unwrap_or(0);
        let last = next_text(blocks, blocks.len(), false).unwrap_or(first);
        wc.cross_sel = Some(CrossBlockSelection {
            anchor_block: first,
            anchor_char: 0,
            focus_block: last,
            focus_char: length(blocks, last).unwrap_or(0),
        });
        if first == last {
            settle(ctx, wc, blocks, &field);
        }
        return false;
    }
    let Some(all) = over_several(wc) else {
        return inside(ctx, wc, data, assets, &field, read_only);
    };
    let step = ctx.input_mut(|i| {
        let pressed = |k: &Key| i.consume_key(Modifiers::SHIFT, *k);
        STEPS.into_iter().find(pressed)
    });
    if step.is_some() {
        wish(ctx, step.map(Wish::Step));
        return false;
    }
    let (start, end) = all.ordered();
    let ends = ctx.input_mut(|i| {
        let to_start = [Key::ArrowLeft, Key::ArrowUp, Key::Escape];
        let mut pressed = |k: Key| i.consume_key(Modifiers::NONE, k);
        if to_start.into_iter().any(&mut pressed) {
            Some(start)
        } else {
            let to_end = [Key::ArrowRight, Key::ArrowDown];
            to_end.into_iter().any(&mut pressed).then_some(end)
        }
    });
    if ends.is_some() {
        wc.cross_sel = None;
        wc.focus_block_req = ends;
        return false;
    }
    // Copy and cut take the selection; whatever writes takes its place.
    let (mut copy, mut cut, mut write, mut paste) = (false, false, false, None);
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Copy => {
                copy = true;
                false
            }
            Event::Cut => {
                copy = true;
                cut = true;
                false
            }
            Event::Paste(words) if !read_only => {
                paste = Some(words.clone());
                false
            }
            Event::Text(_) => {
                write = true;
                true
            }
            Event::Key {
                key: Key::Enter,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => {
                write = true;
                true
            }
            _ => true,
        });
    });
    if copy {
        clip::copy(ctx, all.extract(blocks), assets);
    }
    if read_only || !(cut || write || paste.is_some()) {
        return false;
    }
    wc.push_undo_step(blocks);
    let look = match blocks.get(start.0) {
        Some(DocBlock::Paragraph { runs, .. }) => style_at(runs, start.1),
        _ => Default::default(),
    };
    let mut to = all.delete_and_merge(blocks);
    if let Some(words) = paste {
        to = data.put_piece(to.0, (to.1, to.1), clip::pasted(&words, look, assets));
    }
    wc.focus_block_req = Some(to);
    wc.cross_sel = None;
    true
}

/// Copy, cut and paste with looks inside one paragraph. The text field knows only letters.
fn inside(
    ctx: &Context,
    wc: &mut WordCraftState,
    data: &mut WordDocumentData,
    assets: &mut NotebookAssets,
    field: &dyn Fn(u32) -> Id,
    read_only: bool,
) -> bool {
    let at = wc.active_block_idx;
    let Some(DocBlock::Paragraph { id, runs, .. }) = data.blocks.get(at) else {
        return false;
    };
    let id = field(*id);
    let own = |e: &Event| matches!(e, Event::Copy | Event::Cut | Event::Paste(_));
    if !ctx.input(|i| i.events.iter().any(own)) || crate::ui::carets::several(ctx, id) {
        return false;
    }
    let state = egui::TextEdit::load_state(ctx, id);
    let Some(r) = state.and_then(|s| s.cursor.char_range()) else {
        return false;
    };
    let r = r.as_sorted_char_range();
    let (a, b): (usize, usize) = (r.start.into(), r.end.into());
    let look = wc.typing_style;
    let look = look.unwrap_or_else(|| style_at(runs, if a < b { a } else { a.saturating_sub(1) }));
    let mut piece = None;
    let mut copy = false;
    ctx.input_mut(|i| {
        i.events.retain_mut(|e| match e {
            Event::Copy => {
                copy = true;
                false
            }
            Event::Cut if a < b && !read_only => {
                copy = true;
                // The text field takes it out, as it does for this key.
                *e = Event::Key {
                    key: Key::Delete,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                true
            }
            Event::Paste(words) if !read_only => {
                let new = clip::pasted(words, look, assets);
                let typing = clip::is_typing(&new, look);
                if !typing {
                    piece = Some(new);
                }
                typing
            }
            _ => true,
        });
    });
    if copy && a < b {
        let chosen = CrossBlockSelection {
            anchor_block: at,
            anchor_char: a,
            focus_block: at,
            focus_char: b,
        };
        clip::copy(ctx, chosen.extract(&data.blocks), assets);
    }
    let Some(piece) = piece else {
        return false;
    };
    wc.push_undo_step(&data.blocks);
    wc.focus_block_req = Some(data.put_piece(at, (a, b), piece));
    true
}

/// A selection that has come back to one paragraph belongs to its text field again.
fn settle(ctx: &Context, wc: &mut WordCraftState, blocks: &[DocBlock], field: &dyn Fn(u32) -> Id) {
    let Some(sel) = wc.cross_sel.take() else {
        return;
    };
    let Some(block) = blocks.get(sel.anchor_block) else {
        return;
    };
    let id = field(block.id());
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange {
        primary: CCursor::new(sel.focus_char),
        secondary: CCursor::new(sel.anchor_char),
        h_pos: None,
    }));
    state.store(ctx, id);
    wc.active_block_idx = sel.anchor_block;
    ctx.memory_mut(|m| m.request_focus(id));
}

/// While paragraph `at` is drawn: `was` is what its text field had selected before this frame.
pub fn during(
    ui: &Ui,
    wc: &mut WordCraftState,
    at: usize,
    id: Id,
    was: Option<CCursorRange>,
    (galley, galley_pos): (&egui::Galley, Pos2),
) {
    let ctx = ui.ctx();
    let row = |c: CCursor| galley.layout_from_cursor(c).row;
    let x = |c: CCursor| galley.pos_from_cursor(c).center().x;
    let last = galley.rows.len().saturating_sub(1);

    let Some(mut all) = wc.cross_sel else {
        // Shift with an arrow at the edge of the paragraph goes on in the next one.
        let Some(was) = was else {
            return;
        };
        let step = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.shift_only() => Some(*key),
                _ => None,
            })
        });
        let leaves = match step {
            Some(Key::ArrowDown) => row(was.primary) == last,
            Some(Key::ArrowUp) => row(was.primary) == 0,
            Some(Key::ArrowRight) => was.primary.index == galley.end().index,
            Some(Key::ArrowLeft) => was.primary.index.0 == 0,
            _ => false,
        };
        if let Some(key) = step.filter(|_| leaves) {
            wc.cross_sel = Some(CrossBlockSelection {
                anchor_block: at,
                anchor_char: was.secondary.index.0,
                focus_block: at,
                focus_char: was.primary.index.0,
            });
            wish(ctx, Some(Wish::Leave(key, x(was.primary))));
            // The field itself has nothing selected; the paragraph is painted from here on.
            let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
            let caret = CCursorRange::one(was.secondary);
            state.cursor.set_char_range(Some(caret));
            state.store(ctx, id);
        }
        return;
    };
    let Some(next) = wished(ctx).filter(|_| all.focus_block == at) else {
        return;
    };
    let here = CCursor::new(all.focus_char);
    let to = match next {
        Wish::Enter { x, from_above } => {
            let line = galley.rows.get(if from_above { 0 } else { last });
            let y = line.map_or(0.0, |r| r.rect().center().y);
            Some(galley.cursor_from_pos(vec2(x, y)))
        }
        Wish::Step(Key::ArrowDown) if row(here) < last => {
            Some(galley.cursor_down_one_row(&here, None).0)
        }
        Wish::Step(Key::ArrowUp) if row(here) > 0 => Some(galley.cursor_up_one_row(&here, None).0),
        Wish::Step(Key::ArrowLeft) if here.index.0 > 0 => {
            Some(galley.cursor_left_one_character(&here))
        }
        Wish::Step(Key::ArrowRight) if here.index < galley.end().index => {
            Some(galley.cursor_right_one_character(&here))
        }
        Wish::Step(Key::Home) => Some(galley.cursor_begin_of_row(&here)),
        Wish::Step(Key::End) => Some(galley.cursor_end_of_row(&here)),
        Wish::Step(key) => {
            wish(ctx, Some(Wish::Leave(key, x(here))));
            None
        }
        Wish::Leave(..) => None,
    };
    if let Some(to) = to {
        all.focus_char = to.index.0;
        wc.cross_sel = Some(all);
        wish(ctx, None);
        let spot = galley.pos_from_cursor(to).translate(galley_pos.to_vec2());
        ui.scroll_to_rect(spot.expand(24.0), None);
        ctx.request_repaint();
    }
}

/// After the paragraphs are drawn: a step that found no more lines goes to the next paragraph.
pub fn after(
    ctx: &Context,
    wc: &mut WordCraftState,
    blocks: &[DocBlock],
    field: impl Fn(u32) -> Id,
) {
    let Some(mut all) = wc.cross_sel else {
        return;
    };
    let (key, x) = match wished(ctx) {
        Some(Wish::Leave(key, x)) => (key, x),
        // The paragraph is not on the screen.
        Some(Wish::Step(key)) => (key, 0.0),
        Some(Wish::Enter { .. }) => return,
        None => {
            if !all.spans_multiple_blocks() {
                settle(ctx, wc, blocks, &field);
            }
            return;
        }
    };
    wish(ctx, None);
    ctx.request_repaint();
    let down = matches!(key, Key::ArrowDown | Key::ArrowRight);
    let next = next_text(blocks, all.focus_block, down);
    let Some(to) = next.filter(|_| STEPS[..4].contains(&key)) else {
        // At the very end the last line is taken to its end.
        let whole = length(blocks, all.focus_block).unwrap_or(0);
        all.focus_char = if down { whole } else { 0 };
        wc.cross_sel = Some(all);
        return;
    };
    all.focus_block = to;
    all.focus_char = if down {
        0
    } else {
        length(blocks, to).unwrap_or(0)
    };
    wc.cross_sel = Some(all);
    if matches!(key, Key::ArrowUp | Key::ArrowDown) {
        wish(
            ctx,
            Some(Wish::Enter {
                x,
                from_above: down,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::wordcraft::ParaProps;

    fn document(lines: &[&str]) -> WordDocumentData {
        let mut data = WordDocumentData::default();
        data.blocks.clear();
        for (i, line) in lines.iter().enumerate() {
            data.blocks.push(DocBlock::Paragraph {
                id: i as u32 + 1,
                text: (*line).into(),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
        }
        data
    }

    /// One frame of a page with a text field for every paragraph.
    fn frame(
        ctx: &Context,
        wc: &mut WordCraftState,
        data: &mut WordDocumentData,
        events: Vec<Event>,
    ) -> Option<String> {
        let field = |id| Id::unique(("field", id));
        let raw = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            before(&ctx, wc, data, &mut NotebookAssets::default(), field, false);
            if let Some((at, caret)) = wc.focus_block_req.take() {
                let id = field(data.blocks[at].id());
                let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
                let caret = CCursorRange::one(CCursor::new(caret));
                state.cursor.set_char_range(Some(caret));
                state.store(&ctx, id);
                wc.active_block_idx = at;
                ctx.memory_mut(|m| m.request_focus(id));
            }
            for at in 0..data.blocks.len() {
                let id = field(data.blocks[at].id());
                let focused = ctx.memory(|m| m.has_focus(id));
                let was = egui::TextEdit::load_state(&ctx, id)
                    .and_then(|s| s.cursor.char_range())
                    .filter(|_| focused);
                if let DocBlock::Paragraph { text, .. } = &mut data.blocks[at] {
                    let out = egui::TextEdit::multiline(text).id(id).show(ui);
                    during(ui, wc, at, id, was, (&out.galley, out.galley_pos));
                }
            }
            after(&ctx, wc, &data.blocks, field);
        });
        out.textures_delta.clear();
        let commands = std::mem::take(&mut out.platform_output.commands);
        commands.into_iter().find_map(|c| {
            let egui::OutputCommand::CopyText(text) = c else {
                return None;
            };
            Some(text)
        })
    }

    fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]
    }

    #[test]
    fn shift_and_arrows_reach_into_the_next_paragraphs() {
        let ctx = Context::default();
        let (mut wc, mut data) = (WordCraftState::default(), document(&["one", "two", "six"]));
        wc.focus_block_req = Some((0, 1));
        let press = |wc: &mut _, data: &mut _, events| {
            let copied = frame(&ctx, wc, data, events);
            frame(&ctx, wc, data, Vec::new());
            copied
        };
        press(&mut wc, &mut data, Vec::new());
        press(&mut wc, &mut data, key(Key::ArrowDown, Modifiers::SHIFT));
        let sel = wc.cross_sel.unwrap();
        assert_eq!((sel.anchor_char, sel.focus_block), (1, 1));
        press(&mut wc, &mut data, key(Key::ArrowDown, Modifiers::SHIFT));
        press(&mut wc, &mut data, key(Key::End, Modifiers::SHIFT));
        let copied = press(&mut wc, &mut data, vec![Event::Copy]);
        assert_eq!(copied.as_deref(), Some("ne\ntwo\nsix"));
        // And back again, until it is one paragraph's own selection.
        press(&mut wc, &mut data, key(Key::ArrowUp, Modifiers::SHIFT));
        press(&mut wc, &mut data, key(Key::ArrowUp, Modifiers::SHIFT));
        assert_eq!(wc.cross_sel, None);
        // What is typed takes the place of the selection.
        press(&mut wc, &mut data, key(Key::A, Modifiers::COMMAND));
        press(&mut wc, &mut data, vec![Event::Text("x".into())]);
        assert_eq!(data.blocks.len(), 1);
        assert!(matches!(&data.blocks[0], DocBlock::Paragraph { text, .. } if text == "x"));
    }

    #[test]
    fn what_is_copied_keeps_its_looks_when_it_is_pasted() {
        use crate::engine::richtext::{BOLD, CharStyle};
        let ctx = Context::default();
        let (mut wc, mut data) = (WordCraftState::default(), document(&["one", "two", "end"]));
        let bold = CharStyle {
            flags: BOLD,
            ..Default::default()
        };
        if let DocBlock::Paragraph { runs, .. } = &mut data.blocks[1] {
            *runs = vec![(3, bold)];
        }
        wc.focus_block_req = Some((0, 2));
        frame(&ctx, &mut wc, &mut data, Vec::new());
        wc.cross_sel = Some(CrossBlockSelection {
            anchor_block: 0,
            anchor_char: 2,
            focus_block: 1,
            focus_char: 3,
        });
        let words = frame(&ctx, &mut wc, &mut data, vec![Event::Copy]).unwrap();
        assert_eq!(words, "e\ntwo");
        wc.cross_sel = None;
        wc.focus_block_req = Some((2, 3));
        frame(&ctx, &mut wc, &mut data, Vec::new());
        frame(&ctx, &mut wc, &mut data, vec![Event::Paste(words)]);
        let lines: Vec<_> = data
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocBlock::Paragraph { text, runs, .. } => Some((text.as_str(), runs.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 4);
        assert_eq!((lines[2].0, lines[3].0), ("ende", "two"));
        assert_eq!(lines[3].1, vec![(3, bold)]);
        assert_eq!(wc.block_undo.len(), 1);
    }
}
