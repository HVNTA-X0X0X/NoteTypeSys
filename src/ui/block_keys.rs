//! The keys that work across the lines of a page, which a text field alone knows nothing about.

use std::ops::Range;
use std::time::Instant;

use eframe::egui::{self, Event, Id, Key, Modifiers, Ui, vec2};
use egui::text::CCursor;
use uuid::Uuid;

use super::knowledge_panes::{InlineLook, edit_job, set_caret};
use crate::engine::block_edit::{self as edit, Caret, History};
use crate::engine::knowledge_blocks as tree;
use crate::engine::knowledge_standalone::NotionBlock;

/// What a key asks for in the line with the caret. Positions count characters.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Enter(Range<usize>),
    Back,
    Forward,
    /// To the line above or below, at this distance from the left.
    Up(f32),
    Down(f32),
    Paste(Range<usize>, String),
}

fn is_url(s: &str) -> bool {
    ["https://", "http://", "notesys://"]
        .iter()
        .any(|p| s.starts_with(p))
        && !s.contains(char::is_whitespace)
}

/// Take the keys out of the input before the text field of the line sees them.
pub fn take(ui: &Ui, field: Id, text: &mut String, look: &InlineLook) -> Option<Ask> {
    let ctx = ui.ctx();
    let range = egui::TextEdit::load_state(ctx, field)?
        .cursor
        .char_range()?;
    let sorted = range.as_sorted_char_range();
    let sel = sorted.start.into()..sorted.end.into();
    let n = text.chars().count();
    let key = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if key(Key::Enter) {
        return Some(Ask::Enter(sel));
    }
    let pasted = ui.input_mut(|i| {
        let at = i.events.iter().position(|e| match e {
            Event::Paste(s) => s.trim_end().contains('\n') || (is_url(s.trim()) && !sel.is_empty()),
            _ => false,
        })?;
        match i.events.remove(at) {
            Event::Paste(s) => Some(s),
            _ => None,
        }
    });
    if let Some(s) = pasted {
        if !is_url(s.trim()) {
            return Some(Ask::Paste(sel, s));
        }
        // A link pasted over words links them.
        let chars: Vec<char> = text.chars().collect();
        let words: String = chars[sel.clone()].iter().collect();
        let link = format!("[{words}]({})", s.trim());
        let head: String = chars[..sel.start].iter().collect();
        let tail: String = chars[sel.end..].iter().collect();
        *text = format!("{head}{link}{tail}");
        set_caret(ctx, field, sel.start + link.chars().count());
        return None;
    }
    if !sel.is_empty() {
        return None;
    }
    if sel.start == 0 && key(Key::Backspace) {
        return Some(Ask::Back);
    }
    if sel.start == n && key(Key::Delete) {
        return Some(Ask::Forward);
    }
    if !ui.input(|i| i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown)) {
        return None;
    }
    let galley = ui.painter().layout_job(edit_job(text, look));
    let place = galley.pos_from_cursor(CCursor::new(sel.start));
    if place.top() < 1.0 && key(Key::ArrowUp) {
        return Some(Ask::Up(place.left()));
    }
    if place.bottom() > galley.size().y - 1.0 && key(Key::ArrowDown) {
        return Some(Ask::Down(place.left()));
    }
    None
}

/// Where the caret comes from when an arrow key has moved it to another line.
#[derive(Clone, Copy, Default)]
struct Arrival {
    x: f32,
    from_below: bool,
}

fn arrival_id() -> Id {
    Id::unique("block_keys_arrival")
}

/// Put the caret of a line that is entered with an arrow key under or over where it was.
pub fn arrive(ui: &Ui, field: Id, text: &str, look: &InlineLook) {
    let ctx = ui.ctx();
    let Some(a) = ctx.data_mut(|d| d.remove_temp::<Arrival>(arrival_id())) else {
        return;
    };
    let galley = ui.painter().layout_job(edit_job(text, look));
    let y = if a.from_below {
        galley.size().y - 2.0
    } else {
        2.0
    };
    let at = galley.cursor_from_pos(vec2(a.x, y)).index;
    set_caret(ctx, field, at.into());
}

/// Do what was asked in line `i`. Returns the line that has the caret now, if the page changed or
/// the caret moved, and whether the page changed.
pub fn act(
    ctx: &egui::Context,
    blocks: &mut Vec<NotionBlock>,
    i: usize,
    ask: Ask,
    side: bool,
) -> (Option<Uuid>, bool) {
    let shown = tree::hidden(blocks);
    let above = (0..i).rev().find(|&j| !shown[j]);
    let caret: Option<Caret> = match ask {
        Ask::Enter(sel) => Some(edit::split(blocks, i, sel)),
        Ask::Back => edit::back(blocks, i, above),
        Ask::Forward => edit::forward(blocks, i),
        Ask::Paste(sel, text) => edit::paste(blocks, i, sel, &text),
        Ask::Up(x) | Ask::Down(x) => {
            let up = matches!(ask, Ask::Up(_));
            let ok = |j: &usize| !shown[*j] && edit::is_text(blocks[*j].kind);
            let to = if up {
                (0..i).rev().find(ok)
            } else {
                (i + 1..blocks.len()).find(ok)
            };
            let arrival = Arrival { x, from_below: up };
            if to.is_some() {
                ctx.data_mut(|d| d.insert_temp(arrival_id(), arrival));
            }
            return (to.map(|j| blocks[j].id), false);
        }
    };
    if let Some((id, at)) = caret {
        set_caret(ctx, Id::unique(("nb_te", id, side)), at);
    }
    (caret.map(|c| c.0), caret.is_some())
}

fn history_id(page: Uuid) -> Id {
    Id::unique(("block_keys_history", page))
}

/// Ctrl+Z and Ctrl+Y for the whole page. Call this before the page is drawn. Returns the line to
/// put the caret in when a step was made.
pub fn undo_keys(ui: &Ui, page: Uuid, blocks: &mut Vec<NotionBlock>, side: bool) -> Option<Uuid> {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let back = ui.input_mut(|i| {
        if i.consume_key(shift, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y) {
            Some(false)
        } else {
            i.consume_key(Modifiers::COMMAND, Key::Z).then_some(true)
        }
    })?;
    let ctx = ui.ctx();
    let (new, place) = ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_default::<Option<History>>(history_id(page));
        h.as_mut()?.step(back)
    })?;
    *blocks = new;
    if let Some((id, at)) = place {
        set_caret(ctx, Id::unique(("nb_te", id, side)), at);
    }
    place.map(|p| p.0).or_else(|| blocks.first().map(|b| b.id))
}

/// Remember the page as it is after this frame.
pub fn remember(ctx: &egui::Context, page: Uuid, blocks: &[NotionBlock]) {
    ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or_default::<Option<History>>(history_id(page));
        slot.get_or_insert_with(|| History::new(blocks))
            .record(blocks, Instant::now());
    });
}
