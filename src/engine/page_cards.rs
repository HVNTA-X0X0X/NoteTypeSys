//! Cards that are written inside pages: `Question :: Answer`, `Term ::: Meaning` for both
//! directions, and `{{hidden}}` words. The text is the only place where they are edited; how well
//! each card is known stays with it when the text around it changes.

use std::collections::HashMap;

use uuid::Uuid;

use super::knowledge_inline;
use super::knowledge_standalone::{KnowledgeNote, NotionBlock, NotionBlockKind, Page};
use crate::model::library::{Flashcard, FlashcardDeck};

/// Cards of deleted lines are kept, so that undoing or moving a line does not lose their history.
const RETIRED: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub block: Uuid,
    /// 0 and 1 for the two directions, 2 and up for hidden words.
    pub slot: u8,
    pub question: String,
    pub answer: String,
}

/// Cheap test that spares most lines the search.
pub fn may_hold(text: &str) -> bool {
    text.contains("::") || text.contains("{{")
}

fn plain(text: &str) -> String {
    let s: String = knowledge_inline::parse(text.trim())
        .into_iter()
        .map(|s| {
            if s.style.math {
                super::tex_text::plain(&s.text)
            } else {
                s.text
            }
        })
        .collect();
    s.trim().to_owned()
}

/// Where `::` or `:::` stands on its own, outside of code. `std::vec` is not a card.
pub fn split(text: &str) -> Option<(&str, &str, bool)> {
    let mut code = false;
    for (i, c) in text.char_indices() {
        if c == '`' {
            code = !code;
        }
        if code || c != ':' || !text[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let rest = &text[i..];
        let n = rest.chars().take_while(|c| *c == ':').count();
        if (2..=3).contains(&n) && (rest.len() == n || rest[n..].starts_with(char::is_whitespace)) {
            let q = text[..i].trim();
            return (!q.is_empty()).then(|| (q, rest[n..].trim(), n == 3));
        }
    }
    None
}

/// The parts of a text between `{{` and `}}`, as byte ranges of the whole `{{…}}`.
fn gaps(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(a) = text[from..].find("{{").map(|i| i + from) {
        let Some(b) = text[a..].find("}}").map(|i| i + a + 2) else {
            break;
        };
        if b > a + 4 {
            out.push(a..b);
        }
        from = b;
    }
    out
}

/// The hidden word itself. Cards from Anki are written `{{c1::word}}` or `{{c1::word::hint}}`.
fn inner(gap: &str) -> &str {
    let s = &gap[2..gap.len() - 2];
    match s.split_once("::") {
        Some((n, rest)) if n.starts_with('c') && n[1..].parse::<u8>().is_ok() => {
            rest.split("::").next().unwrap_or(rest)
        }
        _ => s,
    }
}

fn of_block(blocks: &[NotionBlock], i: usize, out: &mut Vec<Found>) {
    let b = &blocks[i];
    if !may_hold(&b.text) || matches!(b.kind, NotionBlockKind::Code | NotionBlockKind::Equation) {
        return;
    }
    let mut add = |slot: u8, q: String, a: String| {
        if !q.is_empty() && !a.is_empty() {
            out.push(Found {
                block: b.id,
                slot,
                question: q,
                answer: a,
            });
        }
    };
    let holes = gaps(&b.text);
    if !holes.is_empty() {
        for (n, hole) in holes.iter().take(200).enumerate() {
            let mut q = String::new();
            let mut at = 0;
            for h in &holes {
                q.push_str(&b.text[at..h.start]);
                q.push_str(if h == hole {
                    "[…]"
                } else {
                    inner(&b.text[h.clone()])
                });
                at = h.end;
            }
            q.push_str(&b.text[at..]);
            add(n as u8 + 2, plain(&q), plain(inner(&b.text[hole.clone()])));
        }
        return;
    }
    let Some((q, a, both)) = split(&b.text) else {
        return;
    };
    let q = plain(q);
    let a = if a.is_empty() {
        // The lines under the question are the answer.
        blocks[i + 1..]
            .iter()
            .take_while(|c| c.indent > b.indent)
            .map(|c| plain(&c.text))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        plain(a)
    };
    add(0, q.clone(), a.clone());
    if both {
        add(1, a, q);
    }
}

pub fn of_page(note: &KnowledgeNote) -> Vec<Found> {
    let mut out = Vec::new();
    for i in 0..note.blocks.len() {
        of_block(&note.blocks, i, &mut out);
    }
    out
}

/// Bring the decks of all pages in line with their text. Returns whether anything has changed.
pub fn sync(notes: &[Page], decks: &mut Vec<FlashcardDeck>) -> bool {
    let pages: Vec<(&KnowledgeNote, Vec<Found>)> = notes
        .iter()
        .filter(|n| !n.trashed)
        .map(|n| (&**n, of_page(n)))
        .filter(|(_, f)| !f.is_empty())
        .collect();
    if pages.is_empty() && decks.iter().all(|d| d.source_note_id.is_none()) {
        return false;
    }

    // All cards that exist, with the page they belong to and whether they are in use.
    let mut pool: Vec<Option<(Uuid, Flashcard, bool)>> = Vec::new();
    let mut old: HashMap<Uuid, FlashcardDeck> = HashMap::new();
    let mut at = Vec::new();
    for (i, d) in decks.iter_mut().enumerate() {
        let Some(page) = d.source_note_id else {
            continue;
        };
        at.push(i);
        let mut d = std::mem::replace(d, FlashcardDeck::new(""));
        let cards = std::mem::take(&mut d.cards);
        let gone = std::mem::take(&mut d.retired);
        pool.extend(cards.into_iter().map(|c| Some((page, c, true))));
        pool.extend(gone.into_iter().map(|c| Some((page, c, false))));
        old.insert(page, d);
    }
    let mut by_text: HashMap<(String, String), Vec<usize>> = HashMap::new();
    let mut by_place: HashMap<(Uuid, u8), usize> = HashMap::new();
    for (i, c) in pool.iter().enumerate() {
        let Some((_, c, _)) = c else { continue };
        let text = (c.question_text.clone(), c.answer_text.clone());
        by_text.entry(text).or_default().push(i);
        if let Some(b) = c.source_block_id {
            // A card in use comes before a retired one with the same place.
            by_place.entry((b, c.source_slot)).or_insert(i);
        }
    }

    let mut changed = false;
    let mut made: Vec<(Uuid, String, Vec<Option<Flashcard>>, Vec<Found>)> = Vec::new();
    // First every card whose text is the same, wherever it has gone to.
    for (note, found) in pages {
        let cards = found
            .iter()
            .map(|f| {
                let same = by_text.get(&(f.question.clone(), f.answer.clone()))?;
                let near = |i: &&usize| {
                    pool[**i]
                        .as_ref()
                        .is_some_and(|(_, c, _)| c.source_block_id == Some(f.block))
                };
                let free = |i: &&usize| pool[**i].is_some();
                let i = *same.iter().find(near).or(same.iter().find(free))?;
                pool[i].take().map(|(page, mut c, used)| {
                    changed |= !used
                        || page != note.id
                        || c.source_block_id != Some(f.block)
                        || c.source_slot != f.slot;
                    c.source_block_id = Some(f.block);
                    c.source_slot = f.slot;
                    c
                })
            })
            .collect();
        made.push((note.id, note.title.clone(), cards, found));
    }
    // Then those that were edited in place, and last the new ones.
    let mut fresh: HashMap<Uuid, FlashcardDeck> = HashMap::new();
    for (page, title, cards, found) in made {
        let mut deck = old.remove(&page).unwrap_or_else(|| {
            changed = true;
            let mut d = FlashcardDeck::new("");
            d.source_note_id = Some(page);
            d
        });
        if deck.title != title {
            deck.title = title;
            changed = true;
        }
        deck.cards = cards
            .into_iter()
            .zip(found)
            .map(|(card, f)| {
                card.unwrap_or_else(|| {
                    changed = true;
                    let place = by_place.get(&(f.block, f.slot));
                    let mut c = place
                        .and_then(|i| pool[*i].take())
                        .map_or_else(|| Flashcard::new("", ""), |(_, c, _)| c);
                    c.question_text = f.question;
                    c.answer_text = f.answer;
                    c.source_block_id = Some(f.block);
                    c.source_slot = f.slot;
                    c
                })
            })
            .collect();
        fresh.insert(page, deck);
    }
    // What is left over is retired. A page that is in the Trash keeps its deck without cards.
    let known: std::collections::HashSet<Uuid> = notes.iter().map(|n| n.id).collect();
    for (page, deck) in old {
        if known.contains(&page) {
            fresh.insert(page, deck);
        } else {
            changed = true;
        }
    }
    for (page, card, used) in pool.into_iter().flatten() {
        changed |= used;
        if let Some(d) = fresh.get_mut(&page) {
            d.retired.push(card);
        }
    }
    for d in fresh.values_mut() {
        let n = d.retired.len().saturating_sub(RETIRED);
        d.retired.drain(..n);
    }

    // Decks keep their place in the list.
    for i in at.into_iter().rev() {
        decks.remove(i);
    }
    let mut fresh: Vec<FlashcardDeck> = fresh.into_values().collect();
    fresh.sort_by_key(|d| (d.created_at, d.id));
    decks.extend(fresh);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(lines: &[&str]) -> Page {
        KnowledgeNote {
            title: "Cells".into(),
            blocks: lines
                .iter()
                .map(|l| {
                    let text = l.trim_start();
                    let mut b = NotionBlock::new(NotionBlockKind::Paragraph, text);
                    b.indent = (l.len() - text.len()) as u8;
                    b
                })
                .collect(),
            ..KnowledgeNote::default()
        }
        .into()
    }

    fn texts(note: &KnowledgeNote) -> Vec<(u8, String, String)> {
        of_page(note)
            .into_iter()
            .map(|f| (f.slot, f.question, f.answer))
            .collect()
    }

    #[test]
    fn cards_are_read_from_lines() {
        let q = |s: u8, a: &str, b: &str| (s, a.to_owned(), b.to_owned());
        let p = page(&[
            "What is **osmosis**? :: Water through a [[Membrane|membrane]]",
            "ATP ::: Energy carrier",
            "Use `a :: b` and std::vec here",
            "The {{mitochondrion}} makes {{c1::ATP::hint}}.",
            "Stages of mitosis ::",
            " Prophase",
            " Metaphase",
            "Not under it",
            ":: no question",
            "no answer ::",
        ]);
        assert_eq!(
            texts(&p),
            [
                q(0, "What is osmosis?", "Water through a membrane"),
                q(0, "ATP", "Energy carrier"),
                q(1, "Energy carrier", "ATP"),
                q(2, "The […] makes ATP.", "mitochondrion"),
                q(3, "The mitochondrion makes […].", "ATP"),
                q(0, "Stages of mitosis", "Prophase\nMetaphase"),
            ]
        );
    }

    #[test]
    fn a_schedule_survives_edits_moves_and_the_trash() {
        let mut notes = vec![page(&["A :: 1", "B :: 2"]), page(&["C :: 3"])];
        let mut decks = vec![FlashcardDeck::new("Mine")];
        assert!(sync(&notes, &mut decks));
        assert!(!sync(&notes, &mut decks), "nothing has changed");
        assert_eq!(decks.len(), 3);
        assert_eq!(decks[0].title, "Mine");
        let first = notes[0].id;
        let deck = |decks: &[FlashcardDeck], id: Uuid| -> Vec<(String, f32)> {
            decks
                .iter()
                .find(|d| d.source_note_id == Some(id))
                .map(|d| {
                    let cards = d.cards.iter();
                    cards
                        .map(|c| (c.question_text.clone(), c.stability))
                        .collect()
                })
                .unwrap_or_default()
        };
        for d in &mut decks[1..] {
            for c in &mut d.cards {
                c.stability = if c.question_text == "A" { 10.0 } else { 20.0 };
            }
        }
        // The answer is corrected.
        notes[0].blocks[0].text = "A :: 1.5".into();
        assert!(sync(&notes, &mut decks));
        assert_eq!(
            deck(&decks, first),
            [("A".into(), 10.0), ("B".into(), 20.0)]
        );
        // The line is cut, and pasted into the other page later.
        let line = notes[0].blocks.remove(0);
        assert!(sync(&notes, &mut decks));
        assert_eq!(deck(&decks, first), [("B".into(), 20.0)]);
        notes[1].blocks.push(NotionBlock::new(line.kind, line.text));
        assert!(sync(&notes, &mut decks));
        assert_eq!(deck(&decks, notes[1].id)[1], ("A".into(), 10.0));
        // A page goes to the Trash and comes back.
        notes[0].trashed = true;
        assert!(sync(&notes, &mut decks));
        assert!(deck(&decks, first).is_empty());
        notes[0].trashed = false;
        assert!(sync(&notes, &mut decks));
        assert_eq!(deck(&decks, first), [("B".into(), 20.0)]);
        // It is deleted for good.
        notes.remove(0);
        assert!(sync(&notes, &mut decks));
        assert!(decks.iter().all(|d| d.source_note_id != Some(first)));
        assert_eq!(decks[0].title, "Mine");
    }
}
