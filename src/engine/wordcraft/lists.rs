//! Lists. The marker stands in the text of its paragraph; here it is set, taken away and counted.

use super::*;
use crate::engine::richtext::{line_prefix, replace_range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Check,
    Number(ListScheme),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Count {
    Decimal,
    Alpha,
    Roman,
}

/// `1.2. ` is the second one below `1`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Number {
    count: Count,
    above: String,
    n: usize,
}

impl Number {
    fn mark(&self) -> String {
        let n = match self.count {
            Count::Decimal => self.n.to_string(),
            Count::Alpha => char::from(b'a' + ((self.n.max(1) - 1) % 26) as u8).to_string(),
            Count::Roman => to_lower_roman(self.n.max(1)),
        };
        if self.above.is_empty() {
            format!("{n}. ")
        } else {
            format!("{}.{n}. ", self.above)
        }
    }

    /// What a marker can mean; the likelier one first.
    fn readings(text: &str) -> Vec<Self> {
        let Some((kind @ ("N. " | "i. " | "a. "), _)) = line_prefix(text) else {
            return Vec::new();
        };
        let head = text.split_once(". ").map_or("", |h| h.0);
        if kind == "N. " {
            let (above, n) = head.rsplit_once('.').unwrap_or(("", head));
            let Ok(n) = n.parse() else {
                return Vec::new();
            };
            return vec![Self {
                count: Count::Decimal,
                above: above.to_owned(),
                n,
            }];
        }
        let of = |count, n| Self {
            count,
            above: String::new(),
            n,
        };
        let roman = (1..400).find(|n| to_lower_roman(*n) == head);
        let mut out: Vec<Self> = roman.map(|n| of(Count::Roman, n)).into_iter().collect();
        if let [b] = head.as_bytes() {
            out.push(of(Count::Alpha, usize::from(b.saturating_sub(b'a')) + 1));
            // Only "i." is where such a list starts.
            if head != "i" {
                out.reverse();
            }
        }
        out
    }
}

/// How the numbers stood when they were last counted, by the paragraph's id. Only numbers that
/// belonged together are changed, so a number somebody wrote at the start of a line stays.
#[derive(Clone, Debug, Default)]
pub struct ListCounts {
    items: rustc_hash::FxHashMap<u32, Item>,
    known: bool,
}

#[derive(Clone, Debug)]
struct Item {
    list: u32,
    start: usize,
    number: Number,
    /// The number above is that of the item above.
    linked: bool,
}

impl ListCounts {
    /// Forgets everything, after the document became another one.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    pub fn forget_item(&mut self, id: u32) {
        self.items.remove(&id);
    }

    pub const fn is_known(&self) -> bool {
        self.known
    }

    /// Counts the lists again after an edit. Returns the paragraphs whose marker changed, and by
    /// how many characters.
    pub fn count(&mut self, blocks: &mut [DocBlock]) -> Vec<(usize, isize)> {
        struct Open {
            level: usize,
            list: u32,
            /// The list this one was in before.
            was: Option<u32>,
            start: usize,
            number: Number,
        }
        let old = std::mem::take(&mut self.items);
        let mut open: Vec<Open> = Vec::new();
        let mut seen: rustc_hash::FxHashMap<u32, usize> = Default::default();
        let mut changed = Vec::new();
        for (at, block) in blocks.iter_mut().enumerate() {
            let DocBlock::Paragraph {
                id,
                text,
                runs,
                props,
            } = block
            else {
                open.clear();
                continue;
            };
            let Some((_, len)) = line_prefix(text) else {
                open.clear();
                continue;
            };
            let deep = level_of(props) * 8;
            let mut readings = Number::readings(text);
            if readings.is_empty() {
                open.retain(|o| o.level < deep);
                continue;
            }
            let parts = |n: &Number| match n.above.as_str() {
                "" => 0,
                a => (a.matches('.').count() + 1).min(7),
            };
            let level = deep + parts(&readings[0]);
            open.retain(|o| o.level <= level);
            let kept = old.get(id).filter(|o| text.starts_with(&o.number.mark()));
            let same = open.last().filter(|o| o.level == level);
            let wanted = same
                .map(|o| o.number.count)
                .or(kept.map(|k| k.number.count));
            if let Some(i) = readings.iter().position(|r| Some(r.count) == wanted) {
                readings.swap(0, i);
            }
            let mut number = readings.swap_remove(0);
            let next = |o: &Open| {
                o.number.count == number.count
                    && (match kept {
                        // Lists below an item that is gone now go on as one.
                        Some(k) => {
                            k.list == o.list
                                || Some(k.list) == o.was
                                || (k.linked && !number.above.is_empty())
                        }
                        // A copied item has the number of the one above it.
                        None => self.known && o.number.n == number.n,
                    } || o.number.n + 1 == number.n)
            };
            let (list, start) = if let Some(o) = same.filter(|o| next(o)) {
                number.n = o.number.n + 1;
                (o.list, o.start)
            } else {
                if let Some(k) = kept {
                    number.n = k.start + seen.get(&k.list).copied().unwrap_or(0);
                }
                (kept.map_or(*id, |k| k.list), number.n)
            };
            let above = open.iter().rev().find(|o| o.level < level);
            let above = above.filter(|o| o.number.count == Count::Decimal);
            let above = above.map(|o| o.number.mark().trim_end_matches(". ").to_owned());
            if parts(&number) > 0
                && kept.is_some_and(|k| k.linked)
                && let Some(a) = &above
            {
                number.above.clone_from(a);
            }
            if let Some(k) = kept {
                *seen.entry(k.list).or_default() += 1;
            }
            let mark = number.mark();
            if !text.starts_with(&mark) {
                set_prefix(text, runs, len, &mark);
                changed.push((at, char_len(&mark) as isize - len as isize));
            }
            let linked = above.as_deref() == Some(number.above.as_str());
            open.retain(|o| o.level < level);
            open.push(Open {
                level,
                list,
                was: old.get(id).map(|o| o.list),
                start,
                number: number.clone(),
            });
            self.items.insert(
                *id,
                Item {
                    list,
                    start,
                    number,
                    linked,
                },
            );
        }
        self.known = true;
        changed
    }
}

impl WordCraftState {
    /// After every edit: lists are counted and comments stay at their words.
    pub fn follow(&mut self, data: &mut WordDocumentData) {
        for (at, by) in self.list_counts.count(&mut data.blocks) {
            self.shift(at, by);
        }
        data.follow_comments(&mut self.comment_places);
    }

    /// The marker of paragraph `at` became longer or shorter, and the cursor goes along.
    pub fn shift(&mut self, at: usize, by: isize) {
        let moved = |c: usize| {
            if c == 0 {
                0
            } else {
                c.saturating_add_signed(by)
            }
        };
        if let Some(cs) = &mut self.cross_sel {
            if cs.anchor_block == at {
                cs.anchor_char = moved(cs.anchor_char);
            }
            if cs.focus_block == at {
                cs.focus_char = moved(cs.focus_char);
            }
        } else if let Some((b, c)) = &mut self.focus_block_req {
            if *b == at {
                *c = moved(*c);
            }
        } else if self.active_block_idx == at {
            self.active_sel = (moved(self.active_sel.0), moved(self.active_sel.1));
            if self.active_sel.0 == self.active_sel.1 {
                self.focus_block_req = Some((at, self.active_sel.1));
            }
        }
    }
}

pub fn level_of(props: &ParaProps) -> usize {
    (props.indent_left_mm / 10.0).round().max(0.0) as usize
}

fn set_prefix(text: &mut String, runs: &mut AttrRuns, old: usize, new: &str) {
    let mut looks = decode_runs(runs, char_len(text));
    let look = looks.first().copied().unwrap_or_default();
    replace_range(text, &mut looks, 0, old, new, look);
    *runs = encode_runs(&looks);
}

/// The text and level of paragraph `at` if it is a list item.
fn item(blocks: &[DocBlock], at: usize) -> Option<(&str, &ParaProps)> {
    match blocks.get(at)? {
        DocBlock::Paragraph { text, props, .. } => {
            line_prefix(text).map(|_| (text.as_str(), props))
        }
        _ => None,
    }
}

fn is_kind(text: &str, kind: ListKind) -> bool {
    match (line_prefix(text).map(|p| p.0), kind) {
        (Some("• " | "◦ " | "▪ "), ListKind::Bullet) | (Some("[ ] " | "[x] "), ListKind::Check) => {
            true
        }
        (Some("N. "), ListKind::Number(s)) => {
            let parts = Number::readings(text)
                .first()
                .is_some_and(|n| !n.above.is_empty());
            s == ListScheme::Hierarchical || (s == ListScheme::Decimal && !parts)
        }
        (Some("a. "), ListKind::Number(s)) => s == ListScheme::LowerAlpha,
        (Some("i. "), ListKind::Number(s)) => {
            matches!(s, ListScheme::LowerRoman | ListScheme::LowerAlpha)
        }
        _ => false,
    }
}

/// The marker for paragraph `at`: the next one of the list it stands in, or the first.
fn marker(blocks: &[DocBlock], at: usize, level: usize, kind: ListKind) -> String {
    let indent = level as f32 * 10.0;
    let scheme = match kind {
        ListKind::Bullet => return ["• ", "◦ ", "▪ "][level % 3].to_owned(),
        ListKind::Check => return "[ ] ".to_owned(),
        ListKind::Number(s) => s,
    };
    let above = (0..at).rev().map_while(|i| item(blocks, i));
    let mut above = above.skip_while(|(_, p)| level_of(p) > level);
    let first = format_list_marker(1, indent, scheme);
    match above.next() {
        Some((text, p)) if level_of(p) == level => {
            let count = Number::readings(&first).first().map(|n| n.count);
            let mut same = Number::readings(text);
            same.retain(|n| Some(n.count) == count);
            same.first().map_or(first, |n| {
                Number {
                    n: n.n + 1,
                    ..n.clone()
                }
                .mark()
            })
        }
        Some((text, _)) if scheme == ListScheme::Hierarchical => {
            let up = Number::readings(text).into_iter().next();
            up.filter(|n| n.count == Count::Decimal).map_or(first, |n| {
                Number {
                    above: n.mark().trim_end_matches(". ").to_owned(),
                    n: 1,
                    ..n
                }
                .mark()
            })
        }
        _ => first,
    }
}

/// Makes the paragraphs `at` items of a list, or plain again if they all are of this kind already.
/// A number format chosen for one item is for its whole list.
pub fn toggle_list(
    blocks: &mut [DocBlock],
    at: &[usize],
    kind: ListKind,
    counts: &mut ListCounts,
) -> bool {
    let text = |b: &DocBlock| match b {
        DocBlock::Paragraph { text, .. } => Some(text.clone()),
        _ => None,
    };
    let mut at: Vec<usize> = at
        .iter()
        .copied()
        .filter(|i| blocks.get(*i).and_then(text).is_some())
        .collect();
    if at.len() > 1 {
        at.retain(|i| text(&blocks[*i]).is_some_and(|t| !t.trim().is_empty()));
    }
    let all = |k| {
        at.iter()
            .all(|i| item(blocks, *i).is_some_and(|(t, _)| is_kind(t, k)))
    };
    let off = !at.is_empty() && all(kind);
    if let [one] = at[..]
        && !off
        && matches!(kind, ListKind::Number(_))
        && !item(blocks, one)
            .map_or(Vec::new(), |(t, _)| Number::readings(t))
            .is_empty()
    {
        let level = item(blocks, one).map_or(0, |(_, p)| level_of(p));
        let inside = |i: &usize| item(blocks, *i).is_some_and(|(_, p)| level_of(p) >= level);
        let from = (0..=one).rev().take_while(inside).last().unwrap_or(one);
        let to = (one..blocks.len()).take_while(inside).last().unwrap_or(one);
        at = (from..=to)
            .filter(|i| item(blocks, *i).is_some_and(|(_, p)| level_of(p) == level))
            .collect();
    }
    for &i in &at {
        let mark = {
            let DocBlock::Paragraph { props, .. } = &blocks[i] else {
                continue;
            };
            if off {
                String::new()
            } else {
                marker(blocks, i, level_of(props), kind)
            }
        };
        if let DocBlock::Paragraph { id, text, runs, .. } = &mut blocks[i] {
            let old = line_prefix(text).map_or(0, |p| p.1);
            set_prefix(text, runs, old, &mark);
            counts.forget_item(*id);
        }
    }
    !at.is_empty()
}

/// Moves the paragraphs one level in or out. List items take the marker of their new level.
pub fn indent(
    blocks: &mut [DocBlock],
    at: &[usize],
    deeper: bool,
    scheme: ListScheme,
    counts: &mut ListCounts,
) -> bool {
    let mut any = false;
    for &i in at {
        let Some(DocBlock::Paragraph { text, props, .. }) = blocks.get(i) else {
            continue;
        };
        let to = (props.indent_left_mm + if deeper { 10.0 } else { -10.0 }).clamp(0.0, 50.0);
        if (to - props.indent_left_mm).abs() < 0.01 {
            continue;
        }
        any = true;
        let level = (to / 10.0).round() as usize;
        let mark = match line_prefix(text) {
            Some(("• " | "◦ " | "▪ ", n)) => {
                Some((n, marker(blocks, i, level, ListKind::Bullet)))
            }
            Some(("N. " | "a. " | "i. ", n)) => {
                Some((n, marker(blocks, i, level, ListKind::Number(scheme))))
            }
            _ => None,
        };
        if let DocBlock::Paragraph {
            id,
            text,
            runs,
            props,
        } = &mut blocks[i]
        {
            props.indent_left_mm = to;
            if let Some((old, mark)) = mark {
                set_prefix(text, runs, old, &mark);
                counts.forget_item(*id);
            }
        }
    }
    any
}

/// Sorts paragraphs by their words. `at` are those that are chosen; with none, it is the list or
/// the paragraphs around `here`. What is deeper in a list goes with its item.
pub fn sort_paragraphs(blocks: &mut [DocBlock], at: &[usize], here: usize, down: bool) -> bool {
    let mut slots: Vec<usize> = at.to_vec();
    if slots.len() < 2 {
        let list = item(blocks, here).is_some();
        let belongs = |i: &usize| match &blocks[*i] {
            DocBlock::Paragraph { text, .. } => {
                line_prefix(text).is_some() == list
                    && !text.trim().is_empty()
                    && blocks[*i].heading_level() == 0
            }
            _ => false,
        };
        if here >= blocks.len() || !belongs(&here) {
            return false;
        }
        let from = (0..=here).rev().take_while(belongs).last().unwrap_or(here);
        let to = (here..blocks.len())
            .take_while(belongs)
            .last()
            .unwrap_or(here);
        slots = (from..=to).collect();
    }
    slots.retain(|i| matches!(blocks.get(*i), Some(DocBlock::Paragraph { .. })));
    if slots.len() < 2 {
        return false;
    }
    let level = |b: &DocBlock| match b {
        DocBlock::Paragraph { text, props, .. } if line_prefix(text).is_some() => level_of(props),
        _ => 0,
    };
    let top = slots.iter().map(|i| level(&blocks[*i])).min().unwrap_or(0);
    let mut groups: Vec<(String, Vec<DocBlock>)> = Vec::new();
    let mut marks = Vec::new();
    for &i in &slots {
        let block = blocks[i].clone();
        let DocBlock::Paragraph { text, .. } = &block else {
            continue;
        };
        let skip = line_prefix(text).map_or(0, |p| p.1);
        if level(&block) == top || groups.is_empty() {
            marks.push(text.chars().take(skip).collect::<String>());
            let words: String = text.chars().skip(skip).collect();
            groups.push((words.trim().to_lowercase(), vec![block]));
        } else if let Some(g) = groups.last_mut() {
            g.1.push(block);
        }
    }
    groups.sort_by(|a, b| if down { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) });
    // Numbers stay where they were; a tick goes with its words.
    for (g, mark) in groups.iter_mut().zip(marks) {
        if let DocBlock::Paragraph { text, runs, .. } = &mut g.1[0]
            && let Some(("N. " | "a. " | "i. ", old)) = line_prefix(text)
            && !Number::readings(&mark).is_empty()
        {
            set_prefix(text, runs, old, &mark);
        }
    }
    for (slot, block) in slots.into_iter().zip(groups.into_iter().flat_map(|g| g.1)) {
        blocks[slot] = block;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(lines: &[&str]) -> Vec<DocBlock> {
        let one = |(i, l): (usize, &&str)| {
            let words = l.trim_start_matches('>');
            DocBlock::Paragraph {
                id: i as u32 + 1,
                text: words.into(),
                runs: Vec::new(),
                props: ParaProps {
                    indent_left_mm: (l.len() - words.len()) as f32 * 10.0,
                    ..Default::default()
                },
            }
        };
        lines.iter().enumerate().map(one).collect()
    }

    fn told(blocks: &[DocBlock]) -> Vec<String> {
        let one = |b: &DocBlock| match b {
            DocBlock::Paragraph { text, props, .. } => {
                format!("{}{text}", ">".repeat(level_of(props)))
            }
            _ => String::new(),
        };
        blocks.iter().map(one).collect()
    }

    fn counted(blocks: &mut [DocBlock]) -> ListCounts {
        let mut counts = ListCounts::default();
        let before = told(blocks);
        counts.count(blocks);
        assert_eq!(told(blocks), before, "opening a document changes nothing");
        counts
    }

    #[test]
    fn numbers_follow_when_items_come_and_go() {
        let mut b = list(&["1. a", "2. b", "3. c", "4. d"]);
        let mut counts = counted(&mut b);
        b.remove(0);
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. b", "2. c", "3. d"]);
        // As after Enter.
        let mut new = list(&["2. new"]).remove(0);
        new.set_id(20);
        b.insert(1, new);
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. b", "2. new", "3. c", "4. d"]);
        b.swap(0, 3);
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. d", "2. new", "3. c", "4. b"]);
        // One item becomes plain, and the rest goes on.
        assert!(toggle_list(
            &mut b,
            &[1],
            ListKind::Number(ListScheme::Decimal),
            &mut counts
        ));
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. d", "new", "2. c", "3. b"]);
    }

    #[test]
    fn numbers_that_are_no_list_stay() {
        let mut b = list(&["1. a", "2024. A good year", "1. x", "2. y", "1. z", "b. q"]);
        let mut counts = counted(&mut b);
        let before = told(&b);
        counts.count(&mut b);
        assert_eq!(told(&b), before);
        // A number typed over starts a list of its own.
        let mut b = list(&["1. a", "2. b", "3. c"]);
        let mut counts = counted(&mut b);
        if let DocBlock::Paragraph { text, .. } = &mut b[1] {
            *text = "7. b".into();
        }
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. a", "7. b", "8. c"]);
    }

    #[test]
    fn levels_count_by_themselves() {
        let mut b = list(&["1. a", ">1.1. b", ">1.2. c", "2. d", ">2.1. e"]);
        let mut counts = counted(&mut b);
        b.remove(0);
        b.remove(1);
        let mut top = list(&["1. new"]).remove(0);
        top.set_id(30);
        b.insert(0, top);
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. new", ">1.1. b", "2. d", ">2.1. e"]);
        indent(&mut b, &[2], true, ListScheme::Hierarchical, &mut counts);
        counts.count(&mut b);
        assert_eq!(told(&b), ["1. new", ">1.1. b", ">1.2. d", ">1.3. e"]);
        indent(
            &mut b,
            &[1, 2],
            false,
            ListScheme::Hierarchical,
            &mut counts,
        );
        counts.count(&mut b);
        assert_eq!(told(&b)[..3], ["1. new", "2. b", "3. d"]);
        let mut b = list(&["• a", "• b"]);
        indent(
            &mut b,
            &[1],
            true,
            ListScheme::Decimal,
            &mut ListCounts::default(),
        );
        assert_eq!(told(&b), ["• a", ">◦ b"]);
    }

    #[test]
    fn several_paragraphs_become_a_list_and_change_kind() {
        let mut counts = ListCounts::default();
        let mut b = list(&["a", "", "b", "c"]);
        let decimal = ListKind::Number(ListScheme::Decimal);
        toggle_list(&mut b, &[0, 1, 2, 3], ListKind::Bullet, &mut counts);
        assert_eq!(told(&b), ["• a", "", "• b", "• c"]);
        toggle_list(&mut b, &[2, 3], decimal, &mut counts);
        assert_eq!(told(&b)[2..], ["1. b", "2. c"]);
        toggle_list(
            &mut b,
            &[3],
            ListKind::Number(ListScheme::LowerAlpha),
            &mut counts,
        );
        assert_eq!(told(&b)[2..], ["a. b", "b. c"]);
        toggle_list(
            &mut b,
            &[2, 3],
            ListKind::Number(ListScheme::LowerAlpha),
            &mut counts,
        );
        assert_eq!(told(&b)[2..], ["b", "c"]);
    }

    #[test]
    fn sorting_moves_whole_paragraphs() {
        let mut b = list(&["Title", "", "1. pear", ">a. x", "2. Apple", "3. fig", "end"]);
        assert!(sort_paragraphs(&mut b, &[], 3, false));
        assert_eq!(
            told(&b),
            ["Title", "", "1. Apple", "2. fig", "3. pear", ">a. x", "end"]
        );
        let mut b = list(&["b", "c", "a"]);
        b.insert(1, DocBlock::PageBreak { id: 9 });
        assert!(sort_paragraphs(&mut b, &[0, 1, 2, 3], 0, true));
        assert_eq!(told(&b), ["c", "", "b", "a"]);
    }
}
