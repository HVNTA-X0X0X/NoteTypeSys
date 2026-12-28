//! One search over everything: notebooks with their PDFs and handwriting, pages, cards, tasks and
//! events. All words have to be in the same place, in any order.

use regex::{Regex, RegexBuilder};
use uuid::Uuid;

use super::knowledge_standalone::KnowledgeSpace;
use crate::model::library::LibraryIndex;

pub use crate::model::archive::PAGE;
const PER_NOTEBOOK: usize = 3;
const PER_KIND: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A notebook and the number of a page, if it is known.
    Notebook(Uuid, Option<usize>),
    /// A Knowledge page and a block on it.
    Note(Uuid, Uuid),
    Deck(Uuid),
    Task(Uuid),
    Event(Uuid),
}

#[derive(Clone, Debug)]
pub struct Found {
    pub place: Place,
    /// Where it is, for people.
    pub name: String,
    pub text: String,
}

struct Words(Vec<Regex>);

impl Words {
    fn new(query: &str) -> Option<Self> {
        let mut words: Vec<&str> = query.split_whitespace().collect();
        // The longest is the rarest, so everything else is looked at least often.
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        if words.first()?.chars().count() < 2 {
            return None;
        }
        let words = words.into_iter().map(|w| {
            let mut one = RegexBuilder::new(&regex::escape(w));
            one.case_insensitive(true).build().ok()
        });
        words.collect::<Option<_>>().map(Self)
    }

    /// Where the first word is, if all of them are there.
    fn find(&self, text: &str) -> Option<usize> {
        let at = self.0[0].find(text)?.start();
        self.0[1..].iter().all(|w| w.is_match(text)).then_some(at)
    }
}

/// The words around byte `at`, on one line.
fn around(text: &str, at: usize) -> String {
    let start = text[..at]
        .char_indices()
        .rev()
        .nth(28)
        .map_or(0, |(i, _)| i);
    // Begin with a whole word.
    let start = match text[start..at].find(char::is_whitespace) {
        Some(gap) if start > 0 => start + gap,
        _ => start,
    };
    let line: String = text[start..].chars().take(110).collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        format!("\u{2026}{line}")
    } else {
        line
    }
}

fn in_pages(words: &Words, corpus: &str, mut hit: impl FnMut(Option<usize>, String) -> bool) {
    // Most notebooks have none of it, which is known after one quick look.
    if words.find(corpus).is_none() {
        return;
    }
    let paged = corpus.contains(PAGE);
    for (i, part) in corpus.split(PAGE).enumerate() {
        if let Some(at) = words.find(part) {
            // What comes before the first page are tags and the text of a document.
            let page = if paged { i.checked_sub(1) } else { None };
            if !hit(page, around(part, at)) {
                return;
            }
        }
    }
}

/// The first page with all words of `query`, for a notebook whose saved text has no page marks yet.
pub fn page_with(nb: &crate::model::document::Notebook, query: &str) -> Option<usize> {
    let words = Words::new(query)?;
    let has = |p: &crate::model::document::Page| words.find(&p.searchable_text()).is_some();
    nb.pages.iter().position(has)
}

/// The pages of the whole library, ready to be searched by meaning.
#[derive(Default)]
pub struct Meaning {
    index: super::semantic_search::Index,
    pages: Vec<(Place, String, String)>,
    /// What the notes were when they were read.
    stand: u64,
}

fn stand(library: &LibraryIndex, space: &KnowledgeSpace) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    for nb in &library.notebooks {
        (
            nb.id,
            nb.trashed,
            nb.locked,
            nb.search_corpus.len(),
            &nb.title,
            nb.modified_at,
        )
            .hash(&mut h);
    }
    for n in &space.notes {
        (n.id, n.trashed, &n.title, n.blocks.len(), n.updated_at).hash(&mut h);
    }
    h.finish()
}

impl Meaning {
    /// Reads the notes again if they have changed.
    pub fn renew(&mut self, library: &LibraryIndex, space: &KnowledgeSpace) {
        let now = stand(library, space);
        if self.stand == now {
            return;
        }
        let mut pages = Vec::new();
        for nb in library.notebooks.iter().filter(|n| !n.trashed && !n.locked) {
            let paged = nb.search_corpus.contains(PAGE);
            for (i, part) in nb.search_corpus.split(PAGE).enumerate() {
                if part.trim().is_empty() {
                    continue;
                }
                let page = if paged { i.checked_sub(1) } else { None };
                let name = match page {
                    Some(p) => format!("{}, page {}", nb.title, p + 1),
                    None => nb.title.clone(),
                };
                pages.push((Place::Notebook(nb.id, page), name, part.to_owned()));
            }
        }
        for n in space.notes.iter().filter(|n| !n.trashed) {
            let Some(first) = n.blocks.first() else {
                continue;
            };
            let text: Vec<&str> = n.blocks.iter().map(|b| b.text.as_str()).collect();
            let text = format!("{}\n{}", n.title, text.join("\n"));
            pages.push((Place::Note(n.id, first.id), n.title.clone(), text));
        }
        self.index = super::semantic_search::Index::new(pages.iter().map(|p| p.2.as_str()));
        self.pages = pages;
        self.stand = now;
    }

    pub fn search(&self, query: &str, most: usize) -> Vec<Found> {
        self.index
            .search(query, most, |i| &self.pages[i].2)
            .into_iter()
            .map(|h| {
                let (place, name, _) = &self.pages[h.page];
                Found {
                    place: *place,
                    name: name.clone(),
                    text: h.snippet,
                }
            })
            .collect()
    }
}

pub fn search(library: &LibraryIndex, space: &KnowledgeSpace, query: &str) -> Vec<Found> {
    let Some(words) = Words::new(query) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let start = |out: &Vec<Found>| out.len() + PER_KIND;

    let full = start(&out);
    for nb in &library.notebooks {
        if nb.trashed || nb.locked || out.len() >= full {
            continue;
        }
        let mut here = 0;
        in_pages(&words, &nb.search_corpus, |page, text| {
            let name = match page {
                Some(p) => format!("{}, page {}", nb.title, p + 1),
                None => nb.title.clone(),
            };
            out.push(Found {
                place: Place::Notebook(nb.id, page),
                name,
                text,
            });
            here += 1;
            here < PER_NOTEBOOK && out.len() < full
        });
    }

    let full = start(&out);
    'notes: for note in space.notes.iter().filter(|n| !n.trashed) {
        for block in &note.blocks {
            if let Some(at) = words.find(&block.text) {
                out.push(Found {
                    place: Place::Note(note.id, block.id),
                    name: note.title.clone(),
                    text: around(&block.text, at),
                });
                if out.len() >= full {
                    break 'notes;
                }
                break;
            }
        }
    }

    let tasks = space.tasks.iter().filter_map(|t| {
        let at = words.find(&t.title)?;
        Some(Found {
            place: Place::Task(t.id),
            name: if t.done { "Done" } else { "To do" }.to_owned(),
            text: around(&t.title, at),
        })
    });
    out.extend(tasks.take(PER_KIND));

    let events = space.events.iter().filter_map(|e| {
        let both = format!("{} {}", e.title, e.notes);
        words.find(&both)?;
        Some(Found {
            place: Place::Event(e.id),
            name: e.date.clone(),
            text: e.title.clone(),
        })
    });
    out.extend(events.take(PER_KIND));

    let cards = library.flashcard_decks.iter().flat_map(|deck| {
        let words = &words;
        deck.cards.iter().filter_map(move |c| {
            let both = format!("{} \u{2192} {}", c.question_text, c.answer_text);
            let at = words.find(&both)?;
            Some(Found {
                place: Place::Deck(deck.id),
                name: deck.title.clone(),
                text: around(&both, at),
            })
        })
    });
    out.extend(cards.take(PER_KIND));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_words_have_to_be_on_one_page() {
        let words = Words::new("carnot ENGINE").unwrap();
        let corpus =
            "#physics\n\u{c}The engine is hot. \u{c}A Carnot cycle, the best engine. \u{c}";
        let mut hits = Vec::new();
        in_pages(&words, corpus, |page, text| {
            hits.push((page, text));
            true
        });
        assert_eq!(
            hits,
            [(Some(1), "A Carnot cycle, the best engine.".to_owned())]
        );
        assert!(Words::new(" a ").is_none(), "one letter finds everything");
        assert!(Words::new("(").is_none());
        assert!(Words::new("f(x").unwrap().find("so f(x) = 2").is_some());
    }

    #[test]
    fn the_words_around_a_hit_are_short_and_whole() {
        let text = "Überall steht irgendein langer Satz, bis dann endlich das Wort Entropie kommt.";
        let at = text.find("Entropie").unwrap();
        let short = around(text, at);
        assert!(
            short.starts_with('\u{2026}') && short.contains("Entropie"),
            "{short}"
        );
        assert_eq!(around("Entropie", 0), "Entropie");
    }

    #[test]
    fn everything_is_found_and_locked_notebooks_stay_silent() {
        let mut library = LibraryIndex::default();
        let mut nb = crate::model::document::Notebook::new_whiteboard("Heat", None);
        nb.pages[0].text_boxes.push(crate::model::ink::TextBox {
            text: "Entropy never decreases".into(),
            ..Default::default()
        });
        library
            .notebooks
            .push(crate::model::archive::build_notebook_meta(&nb, 0));
        let mut space = KnowledgeSpace::default();
        space
            .tasks
            .push(crate::engine::knowledge_standalone::KnowledgeTask {
                title: "Read about entropy".into(),
                ..Default::default()
            });
        let places: Vec<_> = search(&library, &space, "entropy")
            .iter()
            .map(|f| f.place)
            .collect();
        assert!(
            places.contains(&Place::Notebook(nb.id, Some(0))),
            "{places:?}"
        );
        assert_eq!(page_with(&nb, "never entropy"), Some(0));
        assert_eq!(page_with(&nb, "enthalpy"), None);
        assert!(places.contains(&Place::Task(space.tasks.last().unwrap().id)));
        library.notebooks[0].locked = true;
        let found = search(&library, &space, "decreases");
        assert!(found.is_empty(), "{found:?}");
    }
}
