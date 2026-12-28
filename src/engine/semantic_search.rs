//! Search by meaning, without a model: a page is found by what goes with the words looked for.
//!
//! Three things widen a query. Endings are cut, so `conserved` finds `conservation`. Words that keep
//! turning up on the same pages of these very notes belong together. And a short list of school
//! subjects helps while there are few notes. Pages are then ranked with BM25, one share per word of
//! the query.

use rustc_hash::FxHashMap;

/// Built-in academic/STEM concept synonym clusters so domain queries match semantically offline.
const CONCEPT_CLUSTERS: &[&[&str]] = &[
    &[
        "energy",
        "conservation",
        "kinetic",
        "potential",
        "joule",
        "work",
        "hamiltonian",
        "thermodynamic",
        "enthalpy",
    ],
    &[
        "derivative",
        "differentiation",
        "slope",
        "tangent",
        "gradient",
        "rate",
        "calculus",
        "velocity",
        "dy/dx",
    ],
    &[
        "integral",
        "integration",
        "antiderivative",
        "area",
        "riemann",
        "simpson",
        "flux",
        "accumulation",
    ],
    &[
        "matrix",
        "determinant",
        "eigenvalue",
        "eigenvector",
        "vector",
        "linear",
        "transpose",
        "orthogonal",
    ],
    &[
        "cell",
        "mitochondria",
        "atp",
        "ribosome",
        "dna",
        "rna",
        "protein",
        "enzyme",
        "photosynthesis",
        "respiration",
    ],
    &[
        "molecule",
        "stoichiometry",
        "molar",
        "reaction",
        "acid",
        "base",
        "ph",
        "oxidation",
        "redox",
        "bond",
        "orbital",
    ],
    &[
        "chord", "harmony", "scale", "melody", "tempo", "bpm", "piano", "rhythm", "cadence",
        "interval", "synth",
    ],
    &[
        "algorithm",
        "complexity",
        "graph",
        "tree",
        "hash",
        "rust",
        "memory",
        "cache",
        "shader",
        "latency",
    ],
    &[
        "history",
        "treaty",
        "revolution",
        "empire",
        "constitution",
        "war",
        "reform",
        "industrial",
        "democracy",
    ],
];

/// How much a word from the list of subjects counts against the word itself.
const SAME_SUBJECT: f32 = 0.3;
/// How much a word of the same pages counts at most.
const SAME_PAGES: f32 = 0.5;
/// How much a word counts that differs by one letter.
const MISTYPED: f32 = 0.7;

/// A page that was found: its number in the order the pages were given.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub page: usize,
    pub score: f32,
    pub snippet: String,
}

#[derive(Default)]
pub struct Index {
    /// The number of each word, without its ending.
    words: FxHashMap<Box<str>, u32>,
    /// Where each word is: page and how often.
    places: Vec<Vec<(u32, u32)>>,
    /// The different words of each page.
    pages: Vec<Vec<u32>>,
    lengths: Vec<u32>,
}

/// The words of a text with where each is, in lower case and without its ending.
fn words(text: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut at = 0;
    text.split(move |c: char| !c.is_alphanumeric())
        .map(move |w| {
            let here = at;
            // Every separator is one letter, which the next word begins behind.
            at += w.len();
            at += text[at..].chars().next().map_or(0, char::len_utf8);
            (here, w)
        })
        .filter(|(_, w)| w.chars().nth(1).is_some())
        .map(|(at, w)| (at, stem(&w.to_lowercase())))
}

/// Cuts the usual endings of English, German and the Romance languages.
fn stem(word: &str) -> String {
    const ENDINGS: [&str; 28] = [
        "ations", "ation", "ungen", "tions", "tion", "ment", "ung", "ing", "ies", "ied", "ive",
        "ate", "ity", "es", "en", "er", "ed", "ly", "al", "ic", "os", "as", "e", "s", "n", "y",
        "a", "o",
    ];
    for end in ENDINGS {
        if let Some(rest) = word.strip_suffix(end)
            && rest.chars().nth(3).is_some()
        {
            return rest.to_owned();
        }
    }
    word.to_owned()
}

/// Whether two words differ by one letter: one more, one less, another, or two swapped.
fn one_apart(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[same..], &b[same..]);
    match (a, b) {
        ([], [_]) | ([_], []) => true,
        ([_, ra @ ..], [_, rb @ ..]) if ra == rb => true,
        ([x, y, ra @ ..], [v, w, rb @ ..]) if x == w && y == v && ra == rb => true,
        _ => a.get(1..) == Some(b) || b.get(1..) == Some(a),
    }
}

impl Index {
    pub fn new<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        let mut index = Self::default();
        for (page, text) in texts.enumerate() {
            let page = page as u32;
            let mut length = 0;
            let mut here = Vec::new();
            for (_, word) in words(text) {
                length += 1;
                let next = index.places.len() as u32;
                let id = *index.words.entry(word.into()).or_insert(next);
                if id == next {
                    index.places.push(Vec::new());
                }
                match index.places[id as usize].last_mut() {
                    Some((p, n)) if *p == page => *n += 1,
                    _ => {
                        index.places[id as usize].push((page, 1));
                        here.push(id);
                    }
                }
            }
            index.pages.push(here);
            index.lengths.push(length);
        }
        index
    }

    /// All words that stand for one word of the query, with how much each counts.
    fn variants(&self, word: &str) -> Vec<(u32, f32)> {
        let mut out: FxHashMap<u32, f32> = FxHashMap::default();
        let mut add = |id: u32, weight: f32| {
            let w = out.entry(id).or_default();
            *w = w.max(weight);
        };
        let exact = self.words.get(word).copied();
        if let Some(id) = exact {
            add(id, 1.0);
            let own = &self.places[id as usize];
            // Counted on the first pages only: what belongs together shows there already.
            let mut with: FxHashMap<u32, u32> = FxHashMap::default();
            for (page, _) in own.iter().take(400) {
                for w in &self.pages[*page as usize] {
                    *with.entry(*w).or_default() += 1;
                }
            }
            let seen = own.len().min(400) as f32;
            let mut near: Vec<(u32, f32)> = with
                .into_iter()
                .filter(|(w, n)| {
                    // Words of every other page say nothing.
                    let pages = self.places[*w as usize].len();
                    *w != id && *n >= 2 && pages * 3 <= self.pages.len().max(9)
                })
                .map(|(w, n)| {
                    let pages = self.places[w as usize].len() as f32;
                    (w, n as f32 / (seen * pages).sqrt())
                })
                .filter(|(_, near)| *near >= 0.3)
                .collect();
            near.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            for (w, near) in near.into_iter().take(12) {
                add(w, SAME_PAGES * near.min(1.0));
            }
        } else if word.chars().count() >= 4 {
            for (other, id) in &self.words {
                if one_apart(word, other) {
                    add(*id, MISTYPED);
                }
            }
        }
        for subject in CONCEPT_CLUSTERS {
            if subject.iter().any(|w| stem(w) == word) {
                for w in *subject {
                    if let Some(id) = self.words.get(stem(w).as_str()) {
                        add(*id, SAME_SUBJECT);
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// The best pages for a query. `text` gives the text of a page again, for the lines to show.
    pub fn search<'a>(
        &self,
        query: &str,
        most: usize,
        text: impl Fn(usize) -> &'a str,
    ) -> Vec<Hit> {
        let asked: Vec<String> = words(query).map(|(_, w)| w).collect();
        if asked.is_empty() || self.pages.is_empty() {
            return Vec::new();
        }
        let count = self.pages.len() as f32;
        let average = (self.lengths.iter().sum::<u32>() as f32 / count).max(1.0);
        let mut total: FxHashMap<u32, (f32, u32)> = FxHashMap::default();
        let mut wanted: FxHashMap<u32, f32> = FxHashMap::default();
        for word in &asked {
            let mut best: FxHashMap<u32, f32> = FxHashMap::default();
            for (id, weight) in self.variants(word) {
                let w = wanted.entry(id).or_default();
                *w = w.max(weight);
                let places = &self.places[id as usize];
                let there = places.len() as f32;
                let rare = ((count - there + 0.5) / (there + 0.5) + 1.0).ln();
                for (page, n) in places {
                    let (n, length) = (*n as f32, self.lengths[*page as usize] as f32);
                    let often = n * 2.2 / (n + 1.2 * (0.25 + 0.75 * length / average));
                    let score = best.entry(*page).or_default();
                    *score = score.max(weight * rare * often);
                }
            }
            for (page, score) in best {
                let t = total.entry(page).or_default();
                *t = (t.0 + score, t.1 + 1);
            }
        }
        let mut hits: Vec<(usize, f32)> = total
            .into_iter()
            .map(|(page, (score, found))| {
                let share = found as f32 / asked.len() as f32;
                (page as usize, score * (0.4 + 0.6 * share))
            })
            .collect();
        hits.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        // What is far behind the best is only noise.
        let least = hits.first().map_or(0.0, |h| h.1 * 0.12);
        hits.truncate(most);
        hits.into_iter()
            .take_while(|h| h.1 >= least)
            .map(|(page, score)| Hit {
                page,
                score,
                snippet: self.lines(text(page), &wanted),
            })
            .collect()
    }

    /// The part of a text with most of the words that were wanted.
    fn lines(&self, text: &str, wanted: &FxHashMap<u32, f32>) -> String {
        const WIDE: usize = 160;
        let marks: Vec<(usize, f32)> = words(text)
            .filter_map(|(at, w)| Some((at, *wanted.get(self.words.get(w.as_str())?)?)))
            .collect();
        let mut best = (0, 0.0);
        let mut from = 0;
        let mut sum = 0.0;
        for (i, (at, weight)) in marks.iter().enumerate() {
            sum += weight;
            while marks[from].0 + WIDE < *at && from < i {
                sum -= marks[from].1;
                from += 1;
            }
            if sum > best.1 {
                best = (marks[from].0, sum);
            }
        }
        // A few words before the first of them.
        let start = text[..best.0]
            .char_indices()
            .rev()
            .filter(|(_, c)| c.is_whitespace())
            .nth(3)
            .map_or(0, |(i, _)| i);
        let line: String = text[start..].chars().take(WIDE + 40).collect();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if start > 0 {
            format!("\u{2026}{line}")
        } else {
            line
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(texts: &[&str], query: &str) -> Vec<usize> {
        let index = Index::new(texts.iter().copied());
        let hits = index.search(query, 5, |i| texts[i]);
        hits.into_iter().map(|h| h.page).collect()
    }

    #[test]
    fn a_subject_is_found_without_its_word() {
        let notes = [
            "The industrial revolution transformed railway transport.",
            "The work-kinetic theorem relates net work to potential joule change.",
            "Shopping: milk, bread and eggs.",
        ];
        assert_eq!(find(&notes, "energy conservation"), [1]);
        assert!(find(&notes, "dinosaur").is_empty());
    }

    #[test]
    fn words_of_the_same_pages_belong_together() {
        let notes = [
            "Bastille stormed in Paris, 1789, by Robespierre and the crowd",
            "Robespierre and the terror. Bastille again.",
            "The guillotine took Robespierre in the end",
            "Pasta with basil",
            "Bicycle repair: chain and brakes",
            "Train times to Bern",
            "Garden plan for spring",
        ];
        let hits = find(&notes, "bastille");
        assert_eq!(hits[..2], [1, 0]);
        // It has not got the word, only what goes with it.
        assert!(hits.contains(&2) && !hits.contains(&3), "{hits:?}");
    }

    #[test]
    fn endings_and_typing_mistakes_do_not_matter() {
        let notes = [
            "Momentum is conserved here",
            "Übungen zur Ableitung",
            "Nothing of it",
        ];
        assert_eq!(find(&notes, "conservation"), [0]);
        assert_eq!(find(&notes, "ableitungen"), [1]);
        assert_eq!(find(&notes, "momentmu"), [0]);
        assert!(one_apart("abcd", "abd") && one_apart("abd", "abcd") && !one_apart("abcd", "acbe"));
    }

    #[test]
    fn the_lines_shown_are_those_with_the_words() {
        let long = format!(
            "{} the mitochondria make energy {}",
            "filler ".repeat(300),
            "end ".repeat(300)
        );
        let index = Index::new([long.as_str()].into_iter());
        let hits = index.search("mitochondria", 1, |_| &long);
        assert!(
            hits[0].snippet.contains("the mitochondria make"),
            "{}",
            hits[0].snippet
        );
    }

    #[test]
    #[ignore = "measures"]
    fn speed() {
        let page = |i: usize| {
            (0..220)
                .map(|w| format!("word{} ", (i * 31 + w * w * 7) % 9000))
                .collect::<String>()
        };
        let pages: Vec<String> = (0..5000).map(page).collect();
        let t = std::time::Instant::now();
        let index = Index::new(pages.iter().map(String::as_str));
        let built = t.elapsed();
        let t = std::time::Instant::now();
        let n = index
            .search("word77 word1234 word5", 20, |i| &pages[i])
            .len();
        println!(
            "5000 pages: index {built:?}, search {:?}, {n} hits",
            t.elapsed()
        );
    }
}
