//! Three-way merge of a text document, paragraph by paragraph (tables, pictures and the other
//! blocks count as one each).
//!
//! The numbers of the blocks say nothing here, as both computers give the next free one to what is
//! new. So each side is compared with the base: what one side removed goes, what a side wrote is
//! put where it was written. A paragraph both sides rewrote stands twice, ours first.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{Map, Value};

use super::merge::Merger;
use crate::engine::richtext::encode_runs;
use crate::engine::text_diff::{Op, diff};
use crate::engine::wordcraft::{DocBlock, WordDocumentData};
use crate::model::document::Notebook;

/// Fields of the document data that are put together here, not by the field-wise merge.
const LISTS: [&str; 7] = [
    "blocks",
    "comments",
    "sources",
    "own_styles",
    "tables",
    "objects",
    "next_id",
];

/// Whether both sides changed the text or what belongs to it. One without the other would not fit.
pub(super) fn both_changed(base: Option<&Notebook>, local: &Notebook, remote: &Notebook) -> bool {
    let same = |a: &Notebook, b: &Notebook| {
        a.flow_text == b.flow_text && a.flow_attrs == b.flow_attrs && a.word_data == b.word_data
    };
    !same(local, remote) && !base.is_some_and(|b| same(b, local) || same(b, remote))
}

/// Where an item of a merged list comes from: its places in our list and in the cloud's.
type From = (Option<usize>, Option<usize>);

/// The items of a list: how each looks, by which they are compared, and its number, which only
/// tells which item was rewritten.
struct Items {
    looks: Vec<String>,
    ids: Vec<u32>,
}

/// Merge three lists. Also says whether both sides wrote something else in the same place.
fn merge_sequence(base: Option<&Items>, local: &Items, remote: &Items) -> (Vec<From>, bool) {
    // Without a base, what both have is taken for it: then nothing counts as removed.
    let mut common = Items {
        looks: Vec::new(),
        ids: Vec::new(),
    };
    if base.is_none() {
        let mut at = 0;
        for op in diff(&local.looks, &remote.looks) {
            if op == Op::Equal {
                common.looks.push(local.looks[at].clone());
                common.ids.push(local.ids[at]);
            }
            at += usize::from(op != Op::Insert);
        }
    }
    let no_base = base.is_none();
    let base = base.unwrap_or(&common);
    let count = base.looks.len();
    // For each item of the base its place in the list, and what is new: at 2n in front of item n
    // of the base, at 2n + 1 instead of it.
    let compare = |list: &Items| {
        let mut kept = Vec::with_capacity(count);
        let mut new = vec![Vec::new(); 2 * count + 1];
        let (mut at, mut from, mut slot) = (0, 0, 0);
        for op in diff(&base.looks, &list.looks) {
            match op {
                Op::Equal => {
                    kept.push(Some(at));
                    from = kept.len();
                    slot = 2 * from;
                }
                Op::Delete => kept.push(None),
                Op::Insert => {
                    let gone = &base.ids[from..kept.len()];
                    if let Some(i) = gone.iter().position(|id| *id == list.ids[at]) {
                        slot = slot.max(2 * (from + i) + 1);
                    }
                    new[slot].push(at);
                }
            }
            at += usize::from(op != Op::Delete);
        }
        (kept, new)
    };
    let ((ours, our_new), (theirs, their_new)) = (compare(local), compare(remote));
    let (mut out, mut twice) = (Vec::new(), false);
    for slot in 0..=2 * count {
        let mut rest = their_new[slot].clone();
        let mut ours_alone = false;
        for &l in &our_new[slot] {
            // The same thing written on both sides is there once.
            let same = rest.iter().position(|r| remote.looks[*r] == local.looks[l]);
            ours_alone |= same.is_none();
            out.push((Some(l), same.map(|r| rest.remove(r))));
        }
        twice |= (slot % 2 == 1 || no_base) && ours_alone && !rest.is_empty();
        out.extend(rest.into_iter().map(|r| (None, Some(r))));
        let n = slot / 2;
        if slot % 2 == 1 && ours[n].is_some() && theirs[n].is_some() {
            out.push((ours[n], theirs[n]));
        }
    }
    (out, twice)
}

/// How an item looks, without what differs between the computers for no reason.
fn looks<T: Serialize>(list: &[T], leave_out: &[&str]) -> Items {
    let looks = list
        .iter()
        .map(|item| {
            let mut v = serde_json::to_value(item).unwrap_or(Value::Null);
            if let Value::Object(m) = &mut v {
                for k in leave_out {
                    m.remove(*k);
                }
            }
            v.to_string()
        })
        .collect();
    Items {
        looks,
        ids: vec![0; list.len()],
    }
}

/// Merge lists of another kind than the text; `take` changes an item of the cloud's before it is
/// put in.
fn merge_items<T: Serialize + Clone>(
    base: Option<&[T]>,
    local: &[T],
    remote: &[T],
    leave_out: &[&str],
    mut take: impl FnMut(&mut T),
) -> Vec<T> {
    let b = base.map(|b| looks(b, leave_out));
    let (l, r) = (looks(local, leave_out), looks(remote, leave_out));
    let picked = merge_sequence(b.as_ref(), &l, &r).0;
    let item = |from: From| match from {
        (Some(l), _) => local.get(l).cloned(),
        (None, r) => {
            let mut item = remote.get(r?)?.clone();
            take(&mut item);
            Some(item)
        }
    };
    picked.into_iter().filter_map(item).collect()
}

fn block_looks(blocks: &[DocBlock]) -> Items {
    let bare = |b: &DocBlock| {
        let mut b = b.clone();
        b.set_id(0);
        serde_json::to_string(&b).unwrap_or_default()
    };
    Items {
        looks: blocks.iter().map(bare).collect(),
        ids: blocks.iter().map(DocBlock::id).collect(),
    }
}

/// `id` if it is free, or a new number.
fn free(id: &mut u32, used: &mut HashSet<u32>) {
    if !used.insert(*id) {
        *id = used.iter().max().map_or(1, |m| m + 1);
        used.insert(*id);
    }
}

pub(super) struct MergedText {
    /// Our notebook with the merged text in it.
    pub local: Notebook,
    /// Both sides rewrote the same paragraph, and both versions are there.
    pub twice: bool,
    /// Settings of the document where ours was kept.
    pub settings: Vec<String>,
}

pub(super) fn merge_text(
    base: Option<&Notebook>,
    local: &Notebook,
    remote: &Notebook,
) -> MergedText {
    // Older files have plain text only.
    let read = |nb: &Notebook| {
        let mut w = nb.word_data.clone();
        w.ensure_blocks_with_attrs(&nb.flow_text, &nb.flow_attrs);
        w
    };
    let (b, l, r) = (base.map(read), read(local), read(remote));
    let b = b.as_ref();

    let base_looks = b.map(|b| block_looks(&b.blocks));
    let (picked, twice) = merge_sequence(
        base_looks.as_ref(),
        &block_looks(&l.blocks),
        &block_looks(&r.blocks),
    );
    let ours = picked.iter().filter_map(|p| l.blocks.get(p.0?));
    let mut used: HashSet<u32> = ours.map(DocBlock::id).collect();
    // The numbers the cloud's blocks have now, for the comments on them.
    let mut now: HashMap<u32, u32> = HashMap::new();
    let mut blocks = Vec::with_capacity(picked.len());
    for (li, ri) in picked {
        let theirs = ri.and_then(|i| r.blocks.get(i));
        let mut block = match li.and_then(|i| l.blocks.get(i)).or(theirs) {
            Some(b) => b.clone(),
            None => continue,
        };
        if li.is_none() {
            let mut id = block.id();
            free(&mut id, &mut used);
            block.set_id(id);
        }
        if let Some(t) = theirs {
            now.insert(t.id(), block.id());
        }
        blocks.push(block);
    }

    let mut ids: HashSet<u32> = l.comments.iter().map(|c| c.id).collect();
    let comments = merge_items(
        b.map(|b| &b.comments[..]),
        &l.comments,
        &r.comments,
        &["id", "char_offset", "block_id"],
        |c| {
            free(&mut c.id, &mut ids);
            c.block_id = now.get(&c.block_id).copied().unwrap_or(c.block_id);
        },
    );
    let mut ids: HashSet<u32> = l.sources.iter().map(|s| s.id).collect();
    let sources = merge_items(
        b.map(|b| &b.sources[..]),
        &l.sources,
        &r.sources,
        &["id"],
        |s| free(&mut s.id, &mut ids),
    );
    let mut own_styles = merge_items(
        b.map(|b| &b.own_styles[..]),
        &l.own_styles,
        &r.own_styles,
        &[],
        |_| {},
    );
    // A style is known by its name.
    let mut names = HashSet::new();
    own_styles.retain(|s| names.insert(s.name.clone()));
    let tables = merge_items(b.map(|b| &b.tables[..]), &l.tables, &r.tables, &[], |_| {});
    let objects = merge_items(
        b.map(|b| &b.objects[..]),
        &l.objects,
        &r.objects,
        &[],
        |_| {},
    );

    let rest = |w: &WordDocumentData| -> Map<String, Value> {
        let mut w = w.clone();
        w.blocks.clear();
        match serde_json::to_value(w) {
            Ok(Value::Object(mut m)) => {
                LISTS.iter().for_each(|k| {
                    m.remove(*k);
                });
                m
            }
            _ => Map::new(),
        }
    };
    let (fields, mut settings) =
        Merger::default().fields(&b.map(rest).unwrap_or_default(), &rest(&l), &rest(&r));
    // The text tracked changes are compared with, and what only older files use.
    settings.retain(|k| !["baseline_text", "baseline_blocks", "para_props"].contains(&k.as_str()));
    let other = serde_json::from_value(Value::Object(fields)).unwrap_or_else(|_| l.clone());
    let word_data = WordDocumentData {
        next_id: used
            .iter()
            .copied()
            .fold(l.next_id.max(r.next_id), u32::max),
        blocks,
        comments,
        sources,
        own_styles,
        tables,
        objects,
        ..other
    };
    let mut local = local.clone();
    let (text, attrs) = word_data.flatten_blocks_with_attrs();
    local.flow_text = text;
    local.flow_attrs = encode_runs(&attrs);
    local.word_data = word_data;
    MergedText {
        local,
        twice,
        settings,
    }
}

#[cfg(test)]
mod tests {
    use super::super::merge::{Conflict, ConflictKind, Merged, merge3};
    use super::*;
    use crate::engine::richtext::{BOLD, CharStyle};
    use crate::engine::wordcraft::DocComment;
    use crate::model::document::DocumentKind;

    fn doc(text: &str) -> Notebook {
        let mut nb = Notebook::quick_scratchpad(None);
        nb.kind = DocumentKind::TextDocument;
        nb.flow_text = text.into();
        nb.word_data.ensure_blocks(text);
        nb
    }

    /// As the editor does it: the blocks change and the flat text follows.
    fn edit(nb: &mut Notebook, change: impl FnOnce(&mut Vec<DocBlock>)) {
        change(&mut nb.word_data.blocks);
        let (text, attrs) = nb.word_data.flatten_blocks_with_attrs();
        (nb.flow_text, nb.flow_attrs) = (text, encode_runs(&attrs));
    }

    fn write(nb: &mut Notebook, at: usize, words: &str) {
        edit(nb, |b| {
            if let DocBlock::Paragraph { text, .. } = &mut b[at] {
                *text = words.into();
            }
        });
    }

    fn insert(nb: &mut Notebook, at: usize, words: &str) -> u32 {
        let id = nb.word_data.alloc_id();
        edit(nb, |b| {
            b.insert(
                at,
                DocBlock::Paragraph {
                    id,
                    text: words.into(),
                    runs: Vec::new(),
                    props: Default::default(),
                },
            )
        });
        id
    }

    fn run(base: Option<&Notebook>, local: &Notebook, remote: &Notebook) -> Merged {
        let none = Default::default();
        let m = merge3(base, local, remote, &none, &none);
        let w = &m.notebook.word_data;
        let ids: HashSet<u32> = w.blocks.iter().map(DocBlock::id).collect();
        assert_eq!(ids.len(), w.blocks.len(), "every block has its own number");
        assert!(ids.iter().all(|i| *i <= w.next_id));
        assert_eq!(w.flatten_blocks_with_attrs().0, m.notebook.flow_text);
        m
    }

    #[test]
    fn different_paragraphs_written_on_two_computers_are_all_there() {
        let base = doc("one\ntwo\nthree\nfour");
        let (mut local, mut remote) = (base.clone(), base.clone());
        write(&mut local, 1, "two, here");
        insert(&mut local, 4, "end, here");
        write(&mut remote, 0, "one, there");
        edit(&mut remote, |b| {
            b.remove(2);
        });
        // Both computers give their new paragraph the same number.
        let id = insert(&mut remote, 1, "new, there");
        remote.word_data.comments.push(DocComment {
            block_id: id,
            body: "about the new one".into(),
            ..Default::default()
        });
        edit(&mut remote, |b| {
            if let DocBlock::Paragraph { text, runs, .. } = &mut b[3] {
                let bold = CharStyle {
                    flags: BOLD,
                    ..Default::default()
                };
                *runs = vec![(text.len() as u32, bold)];
            }
        });
        let m = run(Some(&base), &local, &remote);
        assert_eq!(
            m.notebook.flow_text,
            "one, there\nnew, there\ntwo, here\nfour\nend, here"
        );
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        let w = &m.notebook.word_data;
        assert_eq!(w.comments[0].block_id, w.blocks[1].id());
        assert!(m.notebook.flow_attrs.iter().any(|(_, s)| s.flags == BOLD));
    }

    #[test]
    fn a_paragraph_both_wrote_in_stands_twice_and_an_edit_beats_a_deletion() {
        let base = doc("one\ntwo\nthree");
        let (mut local, mut remote) = (base.clone(), base.clone());
        write(&mut local, 0, "one, here");
        write(&mut remote, 0, "one, there");
        edit(&mut local, |b| {
            b.pop();
        });
        write(&mut remote, 2, "three, there");
        let m = run(Some(&base), &local, &remote);
        assert_eq!(
            m.notebook.flow_text,
            "one, here\none, there\ntwo\nthree, there"
        );
        assert_eq!(
            m.conflicts,
            vec![Conflict {
                page_id: None,
                kind: ConflictKind::Text
            }]
        );
    }

    #[test]
    fn without_a_base_nothing_is_dropped_and_older_files_have_plain_text() {
        let plain = |t: &str| Notebook {
            word_data: Default::default(),
            ..doc(t)
        };
        let m = run(None, &plain("same\nhere\nend"), &plain("same\nthere\nend"));
        assert_eq!(m.notebook.flow_text, "same\nhere\nthere\nend");
        let base = plain("a\nb");
        let m = run(Some(&base), &plain("a, here\nb"), &plain("a\nb, there"));
        assert_eq!(m.notebook.flow_text, "a, here\nb, there");
    }
}
