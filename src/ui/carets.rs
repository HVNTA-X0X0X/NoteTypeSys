//! Several carets in one text: Ctrl+D takes the next same word along, Ctrl+Shift+L all of them,
//! and Alt+click sets one more. What is typed at one is typed at all.

use std::ops::Range;

use eframe::egui::{self, Id, Key, Modifiers, Rect, Ui, pos2, vec2};
use egui::text::{CCursor, CCursorRange};

use super::theme::accent_color;

/// The field, the other carets as ranges of characters, and how it was before this frame.
#[derive(Clone, Debug, Default)]
struct Many {
    field: Option<Id>,
    others: Vec<Range<usize>>,
    text: String,
    own: Range<usize>,
}

fn key() -> Id {
    Id::unique("many_carets")
}

fn own(ctx: &egui::Context, field: Id) -> Option<Range<usize>> {
    let r = egui::TextEdit::load_state(ctx, field)?
        .cursor
        .char_range()?;
    let r = r.as_sorted_char_range();
    Some(r.start.into()..r.end.into())
}

fn select(ctx: &egui::Context, field: Id, r: &Range<usize>) {
    let mut st = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let range = CCursorRange::two(CCursor::new(r.start), CCursor::new(r.end));
    st.cursor.set_char_range(Some(range));
    st.store(ctx, field);
}

fn word_at(text: &[char], at: usize) -> Range<usize> {
    let inside = |c: &char| c.is_alphanumeric() || *c == '_';
    let from = text[..at]
        .iter()
        .rposition(|c| !inside(c))
        .map_or(0, |i| i + 1);
    let to = text[at..]
        .iter()
        .position(|c| !inside(c))
        .map_or(text.len(), |i| at + i);
    from..to
}

/// Where `what` stands after `from`, or else from the beginning, but not where it is taken.
fn next(text: &[char], what: &[char], from: usize, taken: &[Range<usize>]) -> Option<Range<usize>> {
    if what.is_empty() || what.len() > text.len() {
        return None;
    }
    let last = text.len() - what.len();
    (from..=last)
        .chain(0..from.min(last + 1))
        .filter(|&i| text[i..i + what.len()] == *what)
        .map(|i| i..i + what.len())
        .find(|r| !taken.iter().any(|t| t.start < r.end && r.start < t.end))
}

/// Old characters that were replaced, and by how many.
pub type Edits = Vec<(Range<usize>, usize)>;

/// The change at `own` made at all `others`, too. `caret` is where the caret stands after it.
/// Gives the text, the own caret, the others, and what was replaced.
fn repeated(
    old: &str,
    new: &str,
    own: &Range<usize>,
    caret: usize,
    others: &[Range<usize>],
) -> Option<(String, usize, Vec<Range<usize>>, Edits)> {
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let after = new.len().checked_sub(caret)?;
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let from = same.min(own.start).min(caret);
    let to = old.len().checked_sub(after)?;
    if to < own.end || from > to {
        return None;
    }
    let (before, behind) = (own.start - from, to - own.end);
    let put = &new[from..caret];
    let mut all: Vec<(Range<usize>, bool)> = others.iter().map(|r| (r.clone(), false)).collect();
    all.push((own.clone(), true));
    all.sort_by_key(|r| r.0.start);
    let mut out: Vec<char> = Vec::with_capacity(new.len() + put.len() * others.len());
    let (mut at, mut mine, mut rest, mut edits) = (0, 0, Vec::new(), Edits::new());
    for (r, is_own) in all {
        let from = r.start.saturating_sub(before).max(at);
        let to = (r.end + behind).min(old.len());
        if from > to || r.start < at {
            continue;
        }
        out.extend(&old[at..from]);
        out.extend(put);
        edits.push((from..to, put.len()));
        at = to;
        if is_own {
            mine = out.len();
        } else {
            rest.push(out.len()..out.len());
        }
    }
    out.extend(&old[at..]);
    Some((out.into_iter().collect(), mine, rest, edits))
}

/// Whether the field has more than one caret.
pub fn several(ctx: &egui::Context, field: Id) -> bool {
    let m: Many = ctx.data(|d| d.get_temp(key())).unwrap_or_default();
    m.field == Some(field) && !m.others.is_empty()
}

/// Before the text field: takes the keys for more carets.
pub fn before(ui: &Ui, field: Id, text: &str) {
    let ctx = ui.ctx();
    let mut m: Many = ctx.data(|d| d.get_temp(key())).unwrap_or_default();
    if !ctx.memory(|mem| mem.has_focus(field)) {
        if m.field == Some(field) {
            ctx.data_mut(|d| d.remove::<Many>(key()));
        }
        return;
    }
    let Some(mut own) = own(ctx, field) else {
        return;
    };
    if m.field != Some(field) {
        m = Many {
            field: Some(field),
            ..Many::default()
        };
    }
    let press = |mods, k| ui.input_mut(|i| i.consume_key(mods, k));
    let all = press(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    let one = press(Modifiers::COMMAND, Key::D);
    let chars: Vec<char> = if all || one {
        text.chars().collect()
    } else {
        Vec::new()
    };
    if (all || one) && own.end <= chars.len() {
        if own.is_empty() {
            own = word_at(&chars, own.start);
        } else if one {
            let mut taken = m.others.clone();
            taken.push(own.clone());
            if let Some(r) = next(&chars, &chars[own.clone()], own.end, &taken) {
                m.others.push(std::mem::replace(&mut own, r));
            }
        }
        if all {
            m.others.clear();
            let what = chars[own.clone()].to_vec();
            while m.others.len() < 500 {
                let mut taken = m.others.clone();
                taken.push(own.clone());
                match next(&chars, &what, own.end, &taken) {
                    Some(r) => m.others.push(r),
                    None => break,
                }
            }
        }
        select(ctx, field, &own);
    }
    if !m.others.is_empty() {
        let plain = |i: &egui::InputState| i.modifiers.is_none();
        let n = text.chars().count();
        if press(Modifiers::NONE, Key::Escape) {
            m.others.clear();
        } else if ui.input(|i| plain(i) && i.key_pressed(Key::ArrowLeft)) {
            for r in &mut m.others {
                let at = if r.start == r.end {
                    r.start.saturating_sub(1)
                } else {
                    r.start
                };
                *r = at..at;
            }
        } else if ui.input(|i| plain(i) && i.key_pressed(Key::ArrowRight)) {
            for r in &mut m.others {
                let at = if r.start == r.end {
                    (r.end + 1).min(n)
                } else {
                    r.end
                };
                *r = at..at;
            }
        } else if ui.input(|i| {
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
                Key::Enter,
                Key::Tab,
            ]
            .iter()
            .any(|k| i.key_pressed(*k))
                || i.pointer.any_pressed() && !i.modifiers.alt
        }) {
            m.others.clear();
        }
    }
    text.clone_into(&mut m.text);
    m.own = own;
    ctx.data_mut(|d| d.insert_temp(key(), m));
}

/// [`after`] for a field that needs only its response.
pub fn finish(
    ui: &Ui,
    field: Id,
    text: &mut String,
    out: egui::text_edit::TextEditOutput,
) -> egui::Response {
    let mut resp = out.response.response;
    if after(ui, field, text, out.galley_pos, &out.galley).is_some() {
        resp.mark_changed();
    }
    resp
}

/// After the text field: repeats the change at the other carets, and paints them.
/// Returns all changes if there was one.
pub fn after(
    ui: &Ui,
    field: Id,
    text: &mut String,
    at: egui::Pos2,
    galley: &egui::Galley,
) -> Option<Edits> {
    let ctx = ui.ctx();
    let mut m = ctx
        .data(|d| d.get_temp::<Many>(key()))
        .filter(|m| m.field == Some(field))?;
    let now = own(ctx, field)?;
    // Alt+click leaves a caret where it was.
    if ui.input(|i| i.modifiers.alt && i.pointer.primary_pressed()) && now != m.own {
        m.others.push(m.own.clone());
    }
    let mut changed = None;
    if !m.others.is_empty() && *text != m.text {
        match repeated(&m.text, text, &m.own, now.end, &m.others) {
            Some((t, caret, others, edits)) => {
                *text = t;
                m.others = others;
                select(ctx, field, &(caret..caret));
                changed = Some(edits);
                ctx.request_repaint();
            }
            None => m.others.clear(),
        }
    } else if !m.others.is_empty() {
        let color = accent_color();
        for r in &m.others {
            let place = |c: usize| galley.pos_from_cursor(CCursor::new(c));
            let (a, b) = (place(r.start), place(r.end));
            let paint = ui.painter();
            if r.start != r.end && a.top() == b.top() {
                let sel = Rect::from_min_max(a.min, pos2(b.left(), b.bottom()));
                paint.rect_filled(sel.translate(at.to_vec2()), 2, color.gamma_multiply(0.25));
            }
            let line = Rect::from_min_size(b.min, vec2(1.5, b.height()));
            paint.rect_filled(line.translate(at.to_vec2()), 0, color);
        }
    }
    ctx.data_mut(|d| d.insert_temp(key(), m));
    changed
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn a_change_at_one_caret_is_made_at_all() {
        let go = |old: &str, new: &str, own: Range<usize>, caret, others: &[Range<usize>]| {
            let r = repeated(old, new, &own, caret, others).unwrap();
            (r.0, r.1, r.2)
        };
        // Typing over a selected word.
        let r = go("cat dog cat", "x dog cat", 0..3, 1, &[8..11]);
        assert_eq!(r, ("x dog x".into(), 1, vec![7..7]));
        // Typing the letter that already follows.
        let r = go("ä ä", "ää ä", 0..0, 1, &[2..2]);
        assert_eq!(r, ("ää ää".into(), 1, vec![4..4]));
        // Backspace between equal letters, and Delete.
        assert_eq!(go("aab aab", "ab aab", 2..2, 1, &[6..6]).0, "ab ab");
        assert_eq!(go("abc abc", "ac abc", 1..1, 1, &[5..5]).0, "ac ac");
        // The own caret is behind the other.
        let r = go("a a", "a ab", 3..3, 4, &[1..1]);
        assert_eq!(r, ("ab ab".into(), 5, vec![2..2]));
        assert!(repeated("abc", "", &(1..1), 5, &[]).is_none());
    }

    #[test]
    fn the_next_same_word_is_found_once() {
        let t: Vec<char> = "on one on on".chars().collect();
        assert_eq!(word_at(&t, 4), 3..6);
        let r = next(&t, &t[0..2], 2, &[]).unwrap();
        assert_eq!(r, 3..5);
        assert_eq!(next(&t, &t[0..2], 12, &[0..2, 3..5, 7..9, 10..12]), None);
    }
}
