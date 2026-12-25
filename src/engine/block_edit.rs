//! Writing across the lines of a page: Enter splits a line, Backspace joins two, a pasted text
//! becomes as many lines as it has, and every step can be taken back.

use std::ops::Range;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::knowledge_blocks as tree;
use super::knowledge_standalone::{NotionBlock, NotionBlockKind};
use super::knowledge_vault::blocks_from_markdown;

/// Where the caret goes: a line and a character in it.
pub type Caret = (Uuid, usize);

const STEPS: usize = 200;
/// Letters typed without a longer pause are taken back together.
const PAUSE: Duration = Duration::from_millis(900);

pub fn is_list(kind: NotionBlockKind) -> bool {
    use NotionBlockKind::{BulletList, NumberedList, Todo};
    matches!(kind, BulletList | NumberedList | Todo)
}

/// Lines that are nothing but text, and can be joined.
pub fn is_text(kind: NotionBlockKind) -> bool {
    use NotionBlockKind::{Heading1, Heading2, Heading3, Paragraph, Quote};
    is_list(kind) || matches!(kind, Paragraph | Heading1 | Heading2 | Heading3 | Quote)
}

/// The byte of a character position.
fn byte(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |c| c.0)
}

fn len(text: &str) -> usize {
    text.chars().count()
}

/// Enter in line `i`, where `sel` is selected.
pub fn split(blocks: &mut Vec<NotionBlock>, i: usize, sel: Range<usize>) -> Caret {
    let b = &mut blocks[i];
    if is_list(b.kind) && b.text.trim().is_empty() {
        // Enter on an empty item leaves the list, one level at a time.
        let id = b.id;
        if b.indent > 0 {
            tree::shift(blocks, i, false);
        } else {
            b.kind = NotionBlockKind::Paragraph;
        }
        return (id, 0);
    }
    let kind = if is_list(b.kind) {
        b.kind
    } else {
        NotionBlockKind::Paragraph
    };
    if sel.end == 0 && !b.text.is_empty() {
        // At the start of a line, the new one goes above.
        let mut new = NotionBlock::new(kind, "");
        new.indent = b.indent;
        let id = b.id;
        blocks.insert(i, new);
        return (id, 0);
    }
    let tail = b.text.split_off(byte(&b.text, sel.end));
    b.text.truncate(byte(&b.text, sel.start));
    let new = NotionBlock::new(kind, tail);
    let id = new.id;
    tree::insert_below(blocks, i, new);
    (id, 0)
}

/// Backspace at the start of line `i`. `above` is the line that is shown over it.
pub fn back(blocks: &mut Vec<NotionBlock>, i: usize, above: Option<usize>) -> Option<Caret> {
    let b = &mut blocks[i];
    if b.kind != NotionBlockKind::Paragraph {
        b.kind = NotionBlockKind::Paragraph;
        return Some((b.id, 0));
    }
    if b.indent > 0 {
        let id = b.id;
        return tree::shift(blocks, i, false).then_some((id, 0));
    }
    let a = above?;
    if b.text.is_empty() && blocks.len() > 1 {
        blocks.remove(i);
        tree::settle(blocks);
        return Some((blocks[a].id, len(&blocks[a].text)));
    }
    // Lines folded away in between would be torn from the one they belong to.
    if a + 1 != i || !is_text(blocks[a].kind) {
        return None;
    }
    Some(join(blocks, a))
}

/// Delete at the end of line `i`: the next one moves up.
pub fn forward(blocks: &mut Vec<NotionBlock>, i: usize) -> Option<Caret> {
    let next = blocks.get(i + 1)?;
    if !is_text(next.kind) {
        return None;
    }
    Some(join(blocks, i))
}

fn join(blocks: &mut Vec<NotionBlock>, a: usize) -> Caret {
    let gone = blocks.remove(a + 1);
    let b = &mut blocks[a];
    let at = len(&b.text);
    b.text.push_str(&gone.text);
    let caret = (b.id, at);
    tree::settle(blocks);
    caret
}

/// Paste `text`, which has several lines, over the selection of line `i`.
pub fn paste(
    blocks: &mut Vec<NotionBlock>,
    i: usize,
    sel: Range<usize>,
    text: &str,
) -> Option<Caret> {
    let mut new = blocks_from_markdown(text);
    if new.is_empty() {
        return None;
    }
    let b = &mut blocks[i];
    let indent = b.indent;
    let tail = b.text.split_off(byte(&b.text, sel.end));
    b.text.truncate(byte(&b.text, sel.start));
    for n in &mut new {
        n.indent = (n.indent + indent).min(tree::MAX_INDENT);
    }
    let first = new.remove(0);
    if b.text.is_empty() {
        let id = b.id;
        *b = NotionBlock { id, ..first };
    } else if is_text(first.kind) {
        b.text.push_str(&first.text);
    } else {
        new.insert(0, first);
    }
    let last = i + new.len();
    blocks.splice(i + 1..i + 1, new);
    tree::settle(blocks);
    let end = &mut blocks[last];
    if !tail.is_empty() && !is_text(end.kind) {
        let rest = NotionBlock::new(NotionBlockKind::Paragraph, tail);
        let id = rest.id;
        blocks.insert(last + 1, rest);
        return Some((id, 0));
    }
    let at = len(&end.text);
    end.text.push_str(&tail);
    Some((end.id, at))
}

/// The steps that were made in one page.
#[derive(Clone, Default)]
pub struct History {
    past: Vec<Vec<NotionBlock>>,
    future: Vec<Vec<NotionBlock>>,
    now: Vec<NotionBlock>,
    last: Option<Instant>,
}

impl History {
    pub fn new(blocks: &[NotionBlock]) -> Self {
        Self {
            now: blocks.to_vec(),
            ..Self::default()
        }
    }

    /// Remember that the page now looks like `blocks`.
    pub fn record(&mut self, blocks: &[NotionBlock], at: Instant) {
        if self.now == blocks {
            return;
        }
        let same_lines = self.now.len() == blocks.len()
            && self
                .now
                .iter()
                .zip(blocks)
                .all(|(a, b)| a.id == b.id && a.kind == b.kind && a.indent == b.indent);
        let typing = same_lines && self.last.is_some_and(|t| at.duration_since(t) < PAUSE);
        let before = std::mem::replace(&mut self.now, blocks.to_vec());
        if !typing || self.past.is_empty() {
            self.past.push(before);
            if self.past.len() > STEPS {
                self.past.remove(0);
            }
        }
        self.future.clear();
        self.last = same_lines.then_some(at);
    }

    /// Take back a step, or make it again. Returns the page and where it has changed.
    pub fn step(&mut self, back: bool) -> Option<(Vec<NotionBlock>, Option<Caret>)> {
        let (from, to) = if back {
            (&mut self.past, &mut self.future)
        } else {
            (&mut self.future, &mut self.past)
        };
        let page = from.pop()?;
        let old = std::mem::replace(&mut self.now, page);
        self.last = None;
        let place = self
            .now
            .iter()
            .enumerate()
            .find(|(i, b)| old.get(*i) != Some(*b))
            .map(|(_, b)| (b.id, len(&b.text)));
        to.push(old);
        Some((self.now.clone(), place))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NotionBlockKind::{BulletList, Heading1, Paragraph, Todo};

    fn page(lines: &[(NotionBlockKind, u8, &str)]) -> Vec<NotionBlock> {
        lines
            .iter()
            .map(|(k, n, t)| {
                let mut b = NotionBlock::new(*k, *t);
                b.indent = *n;
                b
            })
            .collect()
    }

    fn view(blocks: &[NotionBlock]) -> Vec<(NotionBlockKind, u8, &str)> {
        blocks
            .iter()
            .map(|b| (b.kind, b.indent, b.text.as_str()))
            .collect()
    }

    #[test]
    fn enter_splits_and_backspace_joins() {
        let mut p = page(&[(Heading1, 0, "Über uns"), (Todo, 0, "one two")]);
        let at = split(&mut p, 0, 4..5);
        assert_eq!(
            view(&p)[..2],
            [(Heading1, 0, "Über"), (Paragraph, 0, "uns")]
        );
        assert_eq!(at, (p[1].id, 0));
        let (id, n) = back(&mut p, 1, Some(0)).unwrap();
        assert_eq!((id, n), (p[0].id, 4));
        assert_eq!(p[0].text, "Überuns");

        split(&mut p, 1, 3..4);
        assert_eq!(view(&p)[1..], [(Todo, 0, "one"), (Todo, 0, "two")]);
        // At the start, the line itself stays what it is and moves down.
        let id = p[1].id;
        assert_eq!(split(&mut p, 1, 0..0), (id, 0));
        assert_eq!(view(&p)[1..3], [(Todo, 0, ""), (Todo, 0, "one")]);
        // Backspace first makes it plain, then joins.
        back(&mut p, 3, Some(2));
        assert_eq!(view(&p)[3], (Paragraph, 0, "two"));
        back(&mut p, 3, Some(2));
        assert_eq!(view(&p)[2], (Todo, 0, "onetwo"));
        assert!(forward(&mut p, 2).is_none());
        forward(&mut p, 0);
        assert_eq!(p[0].text, "Überuns");
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn an_empty_item_leaves_the_list() {
        let mut p = page(&[(BulletList, 0, "a"), (BulletList, 1, "")]);
        split(&mut p, 1, 0..0);
        assert_eq!(view(&p)[1], (BulletList, 0, ""));
        split(&mut p, 1, 0..0);
        assert_eq!(view(&p)[1], (Paragraph, 0, ""));
        let (id, n) = back(&mut p, 1, Some(0)).unwrap();
        assert_eq!((id, n, p.len()), (p[0].id, 1, 1));
        assert!(back(&mut p, 0, None).is_some());
        assert!(back(&mut p, 0, None).is_none(), "nothing is above");
    }

    #[test]
    fn a_pasted_text_becomes_lines() {
        let mut p = page(&[(Paragraph, 0, "start end")]);
        let at = paste(&mut p, 0, 6..6, "one\n- two\n- three").unwrap();
        let want = [
            (Paragraph, 0, "start one"),
            (BulletList, 0, "two"),
            (BulletList, 0, "threeend"),
        ];
        assert_eq!(view(&p), want);
        assert_eq!(at, (p[2].id, 5));
        let mut p = page(&[(Paragraph, 0, "")]);
        let id = p[0].id;
        paste(&mut p, 0, 0..0, "# Title\n\ntext").unwrap();
        assert_eq!((p[0].kind, p[0].id), (Heading1, id));
        assert_eq!(p.last().unwrap().text, "text");
    }

    #[test]
    fn steps_are_taken_back_and_made_again() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = page(&[(Paragraph, 0, "")]);
        let mut h = History::new(&p);
        for (i, text) in ["a", "ab", "abc"].iter().enumerate() {
            p[0].text = (*text).into();
            h.record(&p, t + ms(100 * i as u64));
        }
        split(&mut p, 0, 3..3);
        h.record(&p, t + ms(400));
        p[1].text = "x".into();
        h.record(&p, t + ms(500));
        let (q, at) = h.step(true).unwrap();
        assert_eq!((q.len(), q[1].text.as_str()), (2, ""));
        assert_eq!(at, Some((p[1].id, 0)));
        assert_eq!(h.step(true).unwrap().0[0].text, "abc");
        assert_eq!(h.step(true).unwrap().0[0].text, "", "one word is one step");
        assert!(h.step(true).is_none());
        assert_eq!(h.step(false).unwrap().0[0].text, "abc");
        // Something new ends what could be made again.
        p.truncate(1);
        p[0].text = "new".into();
        h.record(&p, t + ms(9000));
        assert!(h.step(false).is_none());
    }
}
