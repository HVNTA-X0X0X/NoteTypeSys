//! Tracked changes, a second version and mail merge taken into the blocks of a document, so that
//! formatting, tables and pictures stay. Changes themselves are found by lines of the flat text.

use super::*;

/// What becomes of one line of the document. Lines are counted before any change.
#[derive(Debug, PartialEq)]
enum Step {
    Remove,
    Write(String),
    /// A line of the other version comes before this one.
    Add(usize, String),
}

/// The lines each block has in the flat text, with the block's place.
fn lines_of(blocks: &[DocBlock]) -> Vec<(usize, String)> {
    let (mut flat, mut attrs) = (String::new(), Vec::new());
    let mut out = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        flat.clear();
        attrs.clear();
        b.flatten_into(&mut flat, &mut attrs);
        out.extend(flat.split('\n').map(|l| (i, l.to_owned())));
    }
    out
}

fn is_para(b: &DocBlock) -> bool {
    matches!(b, DocBlock::Paragraph { .. })
}

/// Words of an object that stand in the flat text. False if they cannot be set.
fn set_flat(block: &mut DocBlock, now: &str) -> bool {
    let slot = match block {
        DocBlock::Table(t) => &mut t.caption,
        DocBlock::Image { caption, .. } => caption,
        DocBlock::Float(f) => &mut f.text,
        DocBlock::Chart(c) => &mut c.title,
        DocBlock::WordArt(w) => &mut w.text,
        DocBlock::FormControl(f) => &mut f.label,
        DocBlock::Equation { latex, .. } => {
            let inner = now.strip_prefix("$$").and_then(|s| s.strip_suffix("$$"));
            let Some(inner) = inner else { return false };
            inner.clone_into(latex);
            return true;
        }
        _ => return false,
    };
    now.clone_into(slot);
    true
}

/// The looks of `new`: words that stay keep theirs, others take those of `from` (the looks `new`
/// has in the other version) or of their neighbour.
fn reworded(
    old: &str,
    looks: &[CharStyle],
    new: &str,
    from: Option<&[CharStyle]>,
) -> Vec<CharStyle> {
    let mut out = Vec::with_capacity(new.len());
    let mut at = 0;
    for op in inline_word_diff(old, new) {
        match op {
            InlineDiffOp::Equal(s) => {
                let n = char_len(s);
                out.extend((at..at + n).map(|i| looks.get(i).copied().unwrap_or_default()));
                at += n;
            }
            InlineDiffOp::Delete(s) => at += char_len(s),
            InlineDiffOp::Insert(s) => {
                let near = looks.get(at.saturating_sub(1)).copied().unwrap_or_default();
                for _ in s.chars() {
                    let theirs = from.and_then(|f| f.get(out.len()));
                    out.push(theirs.copied().unwrap_or(near));
                }
            }
        }
    }
    out
}

/// The looks of the line that starts at `line` lines into paragraph `b`.
fn line_looks(b: &DocBlock, line: usize) -> Vec<CharStyle> {
    let DocBlock::Paragraph { text, runs, .. } = b else {
        return Vec::new();
    };
    let start: usize = text.split('\n').take(line).map(|l| char_len(l) + 1).sum();
    let len = text.split('\n').nth(line).map_or(0, char_len);
    let all = decode_runs(runs, char_len(text));
    all.into_iter().skip(start).take(len).collect()
}

struct Piece {
    /// From the other version, and which block of it.
    key: (bool, usize),
    lines: Vec<(String, Vec<CharStyle>)>,
}

/// The document `into` with `steps` taken, which name lines of it in order. `other` is the version
/// the changes come from, as far as its blocks are known; `same` says that both are versions of
/// one document, where equal ids mean the same block. Whether an object whose line is removed
/// goes too, `goes` decides.
fn take_steps(
    into: &[DocBlock],
    other: Option<&[DocBlock]>,
    same: bool,
    steps: &[(usize, Step)],
    goes: impl Fn(&DocBlock) -> bool,
    mut new_id: impl FnMut() -> u32,
) -> Vec<DocBlock> {
    let ours = lines_of(into);
    let theirs = other.map(lines_of).unwrap_or_default();
    let nth = |lines: &[(usize, String)], at: usize| {
        let b = lines[at].0;
        lines[..at].iter().rev().take_while(|l| l.0 == b).count()
    };
    let from = |line: usize| theirs.get(line).zip(other).map(|((b, _), o)| (*b, &o[*b]));
    let mut out: Vec<Piece> = Vec::new();
    let mut gone = std::collections::BTreeSet::new();
    let mut push = |key: (bool, usize), line: (String, Vec<CharStyle>)| match out.last_mut() {
        Some(p) if p.key == key => p.lines.push(line),
        _ => out.push(Piece {
            key,
            lines: vec![line],
        }),
    };
    let mut steps = steps.iter().peekable();
    for at in 0..=ours.len() {
        let here = ours.get(at).map(|(b, _)| (*b, nth(&ours, at)));
        let mut own = None;
        while let Some((_, step)) = steps.next_if(|(line, _)| *line <= at) {
            let Step::Add(line, text) = step else {
                own = Some(step);
                continue;
            };
            let source = from(*line);
            let looks = source.map_or_else(Vec::new, |(_, b)| line_looks(b, nth(&theirs, *line)));
            let id_of = |i: usize| into.get(i).map(DocBlock::id);
            let joins = |i: usize| match source {
                Some((_, b)) => same && id_of(i) == Some(b.id()),
                None => false,
            };
            let above = at.checked_sub(1).map(|a| ours[a].0);
            let key = match (above, here) {
                // In the middle of a paragraph with several lines.
                (_, Some((b, n))) if n > 0 => (false, b),
                (Some(b), _) if joins(b) => (false, b),
                (_, Some((b, _))) if joins(b) => (false, b),
                _ => match source {
                    // An object that has only moved is there already.
                    Some((_, b))
                        if same && !is_para(b) && into.iter().any(|x| x.id() == b.id()) =>
                    {
                        continue;
                    }
                    Some((b, _)) => (true, b),
                    // Nothing is known but the words: every line is a paragraph.
                    None => (true, usize::MAX - *line),
                },
            };
            push(key, (text.clone(), looks));
        }
        let Some((b, n)) = here else { break };
        let now = &ours[at].1;
        match own {
            None => push((false, b), (now.clone(), line_looks(&into[b], n))),
            Some(Step::Write(text)) => {
                let looks = line_looks(&into[b], n);
                push(
                    (false, b),
                    (text.clone(), reworded(now, &looks, text, None)),
                );
            }
            Some(_) if is_para(&into[b]) => {}
            Some(_) if goes(&into[b]) => {
                gone.insert(b);
            }
            Some(_) => push((false, b), (now.clone(), Vec::new())),
        }
    }

    let mut used = std::collections::BTreeSet::new();
    let mut done = Vec::with_capacity(out.len());
    for Piece { key, lines } in out {
        if !key.0 && gone.contains(&key.1) {
            continue;
        }
        let mut words = String::new();
        let mut looks = Vec::new();
        for (i, (line, mut l)) in lines.into_iter().enumerate() {
            if i > 0 {
                words.push('\n');
                looks.push(CharStyle::default());
            }
            l.resize(char_len(&line), CharStyle::default());
            words.push_str(&line);
            looks.append(&mut l);
        }
        let kept = if key.0 {
            other.and_then(|o| o.get(key.1))
        } else {
            into.get(key.1)
        };
        let mut block = kept.cloned().unwrap_or_else(|| {
            if words == "\x0C" {
                DocBlock::PageBreak { id: 0 }
            } else {
                DocBlock::Paragraph {
                    id: 0,
                    text: String::new(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                }
            }
        });
        if let DocBlock::Paragraph { text, runs, .. } = &mut block {
            *text = words;
            *runs = encode_runs(&looks);
        } else {
            let (mut flat, mut attrs) = (String::new(), Vec::new());
            block.flatten_into(&mut flat, &mut attrs);
            if flat != words && !set_flat(&mut block, &words) && same {
                // Its words cannot be set one by one: the other version has the whole of it.
                let id = block.id();
                if let Some(b) = other.and_then(|o| o.iter().find(|b| b.id() == id)) {
                    block = b.clone();
                }
            }
        }
        if block.id() == 0 || (key.0 && !same) || !used.insert(block.id()) {
            block.set_id(new_id());
            used.insert(block.id());
        }
        done.push(block);
    }
    if done.is_empty() {
        let mut empty = WordDocumentData::default();
        empty.ensure_blocks("");
        empty.blocks[0].set_id(new_id());
        done = empty.blocks;
    }
    done
}

/// The steps that turn `into` into `other`. Objects are told apart by their ids, not their words.
fn steps_between(into: &[DocBlock], other: &[DocBlock]) -> Vec<(usize, Step)> {
    let marked = |blocks: &[DocBlock], lines: &[(usize, String)]| -> Vec<String> {
        let mark = |l: &(usize, String)| match &blocks[l.0] {
            b if is_para(b) => l.1.clone(),
            b => format!("\u{1}{}", b.id()),
        };
        lines.iter().map(mark).collect()
    };
    let (a, b) = (lines_of(into), lines_of(other));
    let (ma, mb) = (marked(into, &a), marked(other, &b));
    let old: Vec<&str> = ma.iter().map(String::as_str).collect();
    let new: Vec<&str> = mb.iter().map(String::as_str).collect();
    let mut out = Vec::new();
    let mut line = 0;
    for pair in crate::engine::text_diff::pair_lines(&old, &new) {
        match pair {
            (Some(i), Some(j)) => {
                line = i + 1;
                let one = is_para(&into[a[i].0]) && is_para(&other[b[j].0]);
                if !one && old[i] != new[j] {
                    out.push((i, Step::Add(j, b[j].1.clone())));
                    out.push((i, Step::Remove));
                } else if a[i].1 != b[j].1 {
                    out.push((i, Step::Write(b[j].1.clone())));
                }
            }
            (Some(i), None) => {
                line = i + 1;
                out.push((i, Step::Remove));
            }
            (None, Some(j)) => out.push((line, Step::Add(j, b[j].1.clone()))),
            (None, None) => {}
        }
    }
    out
}

/// One change as steps: undone in the revised text, or done in the text before it.
fn steps_of(rev: &TrackedRevision, undo: bool) -> (usize, Step) {
    let (at, line, words, gone) = if undo {
        (
            rev.new_line,
            rev.old_line,
            &rev.before,
            RevisionKind::Insert,
        )
    } else {
        (rev.old_line, rev.new_line, &rev.after, RevisionKind::Delete)
    };
    let step = match rev.kind {
        RevisionKind::Replace => Step::Write(words.clone()),
        k if k == gone => Step::Remove,
        _ => Step::Add(line, words.clone()),
    };
    (at, step)
}

impl WordDocumentData {
    /// From here on changes are tracked; the document as it is now is what they are compared with.
    pub fn start_tracking(&mut self) {
        self.baseline_text = Some(self.flatten_blocks_to_flow());
        self.baseline_blocks.clone_from(&self.blocks);
    }

    /// The blocks of the text that changes are compared with. Older files have only its words.
    fn baseline(&self) -> Option<Vec<DocBlock>> {
        let flat = |blocks: &[DocBlock]| {
            let lines = lines_of(blocks).into_iter().map(|l| l.1);
            lines.collect::<Vec<_>>().join("\n")
        };
        let known = !self.baseline_blocks.is_empty()
            && self.baseline_text.as_deref() == Some(flat(&self.baseline_blocks).as_str());
        known.then(|| self.baseline_blocks.clone())
    }

    pub fn accept_change(&mut self, rev: &TrackedRevision) {
        let Some(text) = &self.baseline_text else {
            return;
        };
        let now = accept_single_revision(text, rev);
        if let Some(base) = self.baseline() {
            let blocks = std::mem::take(&mut self.blocks);
            let goes = |b: &DocBlock| blocks.iter().all(|x| x.id() != b.id());
            let steps = [steps_of(rev, false)];
            let id = || self.alloc_id();
            self.baseline_blocks = take_steps(&base, Some(&blocks), true, &steps, goes, id);
            self.blocks = blocks;
        }
        self.baseline_text = Some(now);
    }

    /// The document with one change undone.
    pub fn without_change(&mut self, rev: &TrackedRevision) -> Vec<DocBlock> {
        let (base, now) = (self.baseline(), self.blocks.clone());
        let id = || self.alloc_id();
        take_steps(
            &now,
            base.as_deref(),
            true,
            &[steps_of(rev, true)],
            |_| true,
            id,
        )
    }

    /// The document with every tracked change undone. Formatting is not tracked and stays.
    pub fn without_changes(&mut self) -> Option<Vec<DocBlock>> {
        let text = self.baseline_text.clone()?;
        let (base, now) = (self.baseline(), self.blocks.clone());
        let steps = match &base {
            Some(b) => steps_between(&now, b),
            None => compare_documents(&text, &self.flatten_blocks_to_flow(), "", "")
                .iter()
                .map(|r| steps_of(r, true))
                .collect(),
        };
        // Without the blocks nobody knows whether an object is new, so it stays.
        let known = base.clone();
        let goes = |b: &DocBlock| {
            let base = known.as_ref();
            base.is_some_and(|k| k.iter().all(|x| x.id() != b.id()))
        };
        let id = || self.alloc_id();
        Some(take_steps(&now, base.as_deref(), true, &steps, goes, id))
    }

    /// The document with the words of a second version, whose blocks may be known. Tables,
    /// pictures and other objects of this one all stay.
    pub fn combined_with(&mut self, text: &str, theirs: Option<&[DocBlock]>) -> Vec<DocBlock> {
        let now = self.blocks.clone();
        let ours = lines_of(&now);
        let their_lines = theirs.map(lines_of);
        let other_thing = |at: usize, line: usize, words: &str| {
            let Some((b, old)) = ours.get(at).filter(|l| !is_para(&now[l.0])) else {
                return false;
            };
            let kind = std::mem::discriminant(&now[*b]);
            match (theirs, their_lines.as_ref().and_then(|l| l.get(line))) {
                (Some(blocks), Some((b, _))) => std::mem::discriminant(&blocks[*b]) != kind,
                _ => !old
                    .split_whitespace()
                    .any(|w| words.split_whitespace().any(|x| x == w)),
            }
        };
        let steps: Vec<_> = compare_documents(&self.flatten_blocks_to_flow(), text, "", "")
            .iter()
            .map(|r| {
                let (at, step) = steps_of(r, false);
                match step {
                    // Other words where a table or picture stands do not become its caption.
                    Step::Write(words) if other_thing(at, r.new_line, &words) => {
                        (at, Step::Add(r.new_line, words))
                    }
                    step => (at, step),
                }
            })
            .collect();
        take_steps(&now, theirs, false, &steps, |_| false, || self.alloc_id())
    }

    /// The document once for every record of `rows`, each on a new page, with its fields filled in.
    pub fn merged_with(&mut self, table: &MailMergeTable, rows: &[usize]) -> Vec<DocBlock> {
        let letter = self.blocks.clone();
        let mut out = Vec::with_capacity((letter.len() + 1) * rows.len());
        for (n, &row) in rows.iter().enumerate() {
            if n > 0 {
                out.push(DocBlock::PageBreak {
                    id: self.alloc_id(),
                });
            }
            for block in &letter {
                let mut block = block.clone();
                fill_in(&mut block, table, row);
                if n > 0 {
                    block.set_id(self.alloc_id());
                }
                out.push(block);
            }
        }
        out
    }
}

/// `text` with the fields of one record, which look like the first letter of the field did.
fn filled(
    text: &str,
    looks: &[CharStyle],
    table: &MailMergeTable,
    row: usize,
) -> Option<(String, Vec<CharStyle>)> {
    let (mut out, mut attrs) = (String::new(), Vec::new());
    let (mut at, mut chars, mut any) = (0, 0, false);
    while at < text.len() {
        let rest = &text[at..];
        let close = if rest.starts_with("{{") {
            rest.find("}}").map(|e| e + 2)
        } else if rest.starts_with('\u{AB}') {
            rest.find('\u{BB}').map(|e| e + '\u{BB}'.len_utf8())
        } else {
            None
        };
        let look = looks.get(chars).copied().unwrap_or_default();
        if let Some(end) = close {
            let field = &rest[..end];
            let value = table.render_record(field, row);
            if value != field {
                attrs.extend(std::iter::repeat_n(look, char_len(&value)));
                out.push_str(&value);
                at += end;
                chars += char_len(field);
                any = true;
                continue;
            }
        }
        let c = rest.chars().next()?;
        out.push(c);
        attrs.push(look);
        at += c.len_utf8();
        chars += 1;
    }
    any.then_some((out, attrs))
}

fn fill_in(block: &mut DocBlock, table: &MailMergeTable, row: usize) {
    let plain = |s: &mut String| {
        if let Some((now, _)) = filled(s, &[], table, row) {
            *s = now;
        }
    };
    match block {
        DocBlock::Paragraph { text, runs, .. } => {
            if let Some((now, looks)) = filled(text, &decode_runs(runs, char_len(text)), table, row)
            {
                *text = now;
                *runs = encode_runs(&looks);
            }
        }
        DocBlock::Table(t) => {
            plain(&mut t.caption);
            for r in 0..t.rows.len() {
                for c in 0..t.rows[r].len() {
                    let looks = t.cell_letters(r, c);
                    if let Some((now, looks)) = filled(&t.rows[r][c], &looks, table, row) {
                        t.rows[r][c] = now;
                        t.set_cell_letters(r, c, &looks);
                    }
                }
            }
        }
        DocBlock::Image {
            caption, side_note, ..
        } => {
            plain(caption);
            plain(side_note);
        }
        DocBlock::Float(f) => plain(&mut f.text),
        DocBlock::WordArt(w) => plain(&mut w.text),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: CharStyle = CharStyle {
        flags: BOLD,
        size_pt: 0,
        font: 0,
        color: 0,
        bg: 0,
        spacing: 0,
        fx: 0,
    };

    fn para(id: u32, text: &str) -> DocBlock {
        DocBlock::Paragraph {
            id,
            text: text.into(),
            runs: encode_runs(&vec![SET; char_len(text)]),
            props: ParaProps {
                shade: id,
                ..Default::default()
            },
        }
    }

    fn image(id: u32, caption: &str) -> DocBlock {
        DocBlock::Image {
            id,
            asset_key: format!("p{id}.png"),
            width_pct: 0.5,
            align: 1,
            wrap: ImageWrap::Inline,
            side_note: String::new(),
            caption: caption.into(),
        }
    }

    fn table(id: u32) -> DocBlock {
        let mut t = DocTable::new(id, 2, 2);
        t.caption = "Table 1".into();
        t.rows[1][1] = "cell".into();
        DocBlock::Table(t)
    }

    fn document() -> WordDocumentData {
        WordDocumentData {
            blocks: vec![
                para(1, "One two three"),
                table(2),
                para(3, ""),
                image(4, ""),
                para(5, "Last line"),
            ],
            next_id: 9,
            ..Default::default()
        }
    }

    fn write(d: &mut WordDocumentData, at: usize, now: &str) {
        if let DocBlock::Paragraph { text, .. } = &mut d.blocks[at] {
            now.clone_into(text);
        }
    }

    #[test]
    fn rejecting_everything_keeps_looks_tables_and_pictures() {
        for blocks_known in [true, false] {
            let mut d = document();
            d.start_tracking();
            let before = d.blocks.clone();
            write(&mut d, 0, "One 2 three four");
            d.blocks.insert(1, para(10, "Added"));
            if blocks_known {
                // The picture and the last line are deleted, a table is added.
                d.blocks.truncate(4);
                d.blocks.push(table(11));
            } else {
                d.baseline_blocks.clear();
            }
            assert_eq!(d.without_changes().unwrap(), before, "{blocks_known}");
        }
    }

    #[test]
    fn what_is_formatted_while_tracking_stays() {
        let mut d = document();
        d.start_tracking();
        d.blocks[1] = {
            let DocBlock::Table(mut t) = table(2) else {
                unreachable!()
            };
            t.rows[0][0] = "typed in a cell".into();
            t.caption = "Renamed".into();
            DocBlock::Table(t)
        };
        let DocBlock::Paragraph { runs, .. } = &mut d.blocks[0] else {
            unreachable!()
        };
        runs.clear();
        write(&mut d, 0, "One two 3");
        let back = d.without_changes().unwrap();
        let DocBlock::Table(t) = &back[1] else {
            unreachable!()
        };
        assert_eq!(
            (t.caption.as_str(), t.rows[0][0].as_str()),
            ("Table 1", "typed in a cell")
        );
        let DocBlock::Paragraph { text, runs, .. } = &back[0] else {
            unreachable!()
        };
        assert_eq!(text, "One two three");
        assert!(runs.iter().all(|r| r.1 == CharStyle::default()));
    }

    #[test]
    fn single_changes_agree_with_the_text() {
        const LINES: [&str; 6] = ["", "a", "the cat sat", "the dog sat", "b\nc\nd", "é 漢字"];
        let mut seed = 5u64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        for _ in 0..2000 {
            let mut d = WordDocumentData::default();
            for _ in 0..1 + random(5) {
                let id = d.alloc_id();
                d.blocks.push(para(id, LINES[random(LINES.len())]));
            }
            d.start_tracking();
            for _ in 0..1 + random(4) {
                let at = random(d.blocks.len());
                match random(4) {
                    0 if d.blocks.len() > 1 => drop(d.blocks.remove(at)),
                    1 => d.blocks.swap(at, 0),
                    2 => {
                        let id = d.alloc_id();
                        d.blocks.insert(at, para(id, LINES[random(LINES.len())]));
                    }
                    _ => write(&mut d, at, LINES[random(LINES.len())]),
                }
            }
            let (base, now) = (d.baseline_text.clone().unwrap(), d.flatten_blocks_to_flow());
            let flat = |blocks| {
                let d = WordDocumentData {
                    blocks,
                    ..Default::default()
                };
                let mut ids: Vec<u32> = d.blocks.iter().map(DocBlock::id).collect();
                ids.sort_unstable();
                assert!(ids.windows(2).all(|w| w[0] != w[1]));
                d.flatten_blocks_to_flow()
            };
            assert_eq!(flat(d.without_changes().unwrap()), base, "{now:?}");
            assert_eq!(flat(d.combined_with(&base, None)), base, "{now:?}");
            let revs = compare_documents(&base, &now, "", "");
            for r in &revs {
                let want = reject_single_revision(&now, r);
                assert_eq!(flat(d.without_change(r)), want, "{base:?} {now:?} {r:?}");
                let mut d = d.clone();
                d.accept_change(r);
                assert_eq!(
                    d.baseline_text.as_deref(),
                    Some(accept_single_revision(&base, r).as_str())
                );
                assert!(d.baseline().is_some(), "{base:?} {now:?} {r:?}");
            }
        }
    }

    #[test]
    fn a_second_version_changes_words_and_leaves_objects() {
        let mut d = document();
        let now = d.combined_with("One two 3\nNew\nLast line", None);
        assert!(now.contains(&table(2)) && now.contains(&image(4, "")));
        let DocBlock::Paragraph {
            text, runs, props, ..
        } = &now[0]
        else {
            unreachable!()
        };
        assert_eq!((text.as_str(), props.shade), ("One two 3", 1));
        assert_eq!(runs, &vec![(9, SET)]);
        let new = |b: &DocBlock| matches!(b, DocBlock::Paragraph { text, .. } if text == "New");
        assert!(now.iter().any(new));
        // Blocks that are known come whole.
        let theirs = [para(1, "One two three"), table(1)];
        let mut mine = WordDocumentData {
            blocks: vec![para(1, "One two three")],
            next_id: 1,
            ..Default::default()
        };
        let now = mine.combined_with("One two three\nTable 1", Some(&theirs));
        assert!(matches!(&now[1], DocBlock::Table(t) if t.rows[1][1] == "cell" && t.id != 1));
    }

    #[test]
    fn a_merged_letter_keeps_its_looks_tables_and_pictures() {
        let mut d = document();
        write(
            &mut d,
            0,
            "Dear «Name», {{IF City == \"Bern\" THEN \"hi\" ELSE \"bye\"}}",
        );
        if let DocBlock::Paragraph { text, runs, .. } = &mut d.blocks[0] {
            let plain = CharStyle::default();
            *runs = vec![(5, plain), (char_len(text) as u32 - 5, SET)];
        }
        if let DocBlock::Table(t) = &mut d.blocks[1] {
            t.rows[0][0] = "«City»".into();
        }
        let table = MailMergeTable::from_csv("Name,City\nAda,Bern\nBo,Rom");
        let all = d.merged_with(&table, &[0, 1]);
        assert_eq!(all.len(), 11);
        assert!(matches!(all[5], DocBlock::PageBreak { .. }));
        let DocBlock::Paragraph { text, runs, .. } = &all[6] else {
            unreachable!()
        };
        assert_eq!(text, "Dear Bo, bye");
        assert_eq!(runs, &vec![(5, CharStyle::default()), (7, SET)]);
        assert!(matches!(&all[7], DocBlock::Table(t) if t.rows[0][0] == "Rom"));
        assert!(matches!(&all[9], DocBlock::Image { asset_key, .. } if asset_key == "p4.png"));
        let ids: std::collections::BTreeSet<_> = all.iter().map(DocBlock::id).collect();
        assert_eq!(ids.len(), 11);
    }
}
