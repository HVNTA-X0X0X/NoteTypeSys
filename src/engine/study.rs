//! Study tools that read a notebook on this computer: smart notes, points missing from the notes,
//! things to do, quizzes and questions about the notes. Nothing is sent anywhere, and every line
//! shown to the reader is a line from their own notes or recordings.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use uuid::Uuid;

use crate::engine::transcript::Cue;
use crate::model::document::Notebook;

/// Where a line comes from, so that the reader can go there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The running text of a text document.
    Body,
    Page(usize),
    Recording {
        clip: Uuid,
        ms: u64,
    },
}

#[derive(Clone, Debug)]
pub struct Passage {
    pub place: Place,
    pub text: String,
}

/// Everything readable in a notebook, in reading order, as sentences and short lines.
pub fn passages(nb: &Notebook, transcripts: &[(Uuid, Vec<Cue>)]) -> Vec<Passage> {
    let mut out = Vec::new();
    push_text(&mut out, Place::Body, &nb.flow_text);
    for (i, page) in nb.pages.iter().enumerate() {
        let place = Place::Page(i);
        push_text(
            &mut out,
            place,
            &super::pdf_text::lines(&page.pdf_text_spans),
        );
        for t in &page.text_boxes {
            push_text(&mut out, place, &t.text);
        }
        for n in &page.sticky_notes {
            push_text(&mut out, place, &n.text);
        }
        let read = if page.recognized_ink.is_empty() {
            page.ocr_spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
        } else {
            page.recognized_ink
                .iter()
                .map(|s| s.text.as_str())
                .collect()
        };
        push_text(&mut out, place, &read.join("\n"));
    }
    for (clip, cues) in transcripts {
        push_cues(&mut out, *clip, cues);
    }
    out
}

/// Split plain text into passages, for text that is not part of a notebook.
pub fn passages_of_text(text: &str) -> Vec<Passage> {
    let mut out = Vec::new();
    let mut code = false;
    let mut plain = String::with_capacity(text.len());
    // The properties at the top are about the page and not a part of what it says.
    let front = text.trim_start().strip_prefix("---\n");
    let text = front
        .and_then(|t| t.split_once("\n---\n"))
        .map_or(text, |(_, rest)| rest);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("![") {
            continue;
        }
        if line.starts_with("```") {
            code = !code;
            continue;
        }
        // Rows of `|---|---|` and rules hold no words, and code makes no sentences.
        if code || (line.len() > 2 && line.chars().all(|c| "-|:* ".contains(c))) {
            continue;
        }
        let words = bare(line);
        plain.push_str(line[..line.len() - words.len()].trim_start_matches(['>', ' ']));
        for span in super::knowledge_inline::parse(words) {
            plain.push_str(&span.text);
        }
        plain.push('\n');
    }
    push_text(&mut out, Place::Body, &plain);
    out
}

fn push_text(out: &mut Vec<Passage>, place: Place, text: &str) {
    for line in unwrap_lines(text) {
        for text in sentences(&line) {
            out.push(Passage { place, text });
        }
    }
}

/// Captions cut sentences at any point, so they are joined first and each sentence keeps the time
/// at which it starts.
pub fn push_cues(out: &mut Vec<Passage>, clip: Uuid, cues: &[Cue]) {
    let mut all = String::new();
    let mut starts = Vec::new();
    for c in cues {
        let t = c.text.trim();
        if t.is_empty() {
            continue;
        }
        if !all.is_empty() {
            all.push(' ');
        }
        starts.push((all.len(), c.start_ms));
        all.push_str(t);
    }
    let mut from = 0;
    for text in sentences(&all) {
        let at = all[from..].find(&text).map_or(from, |i| from + i);
        let ms = starts
            .iter()
            .rev()
            .find(|(i, _)| *i <= at)
            .map_or(0, |(_, ms)| *ms);
        from = at + text.len();
        out.push(Passage {
            place: Place::Recording { clip, ms },
            text,
        });
    }
}

/// Undo hard line breaks inside a paragraph, as they come out of a PDF. A new line starts after a
/// full stop, before a bullet, and around short lines such as headings.
fn unwrap_lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut join = false;
    for raw in text.lines() {
        let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            join = false;
            continue;
        }
        let bullet = line.starts_with(['-', '*', '•', '#', '[', '→']);
        let continues = line.chars().next().is_some_and(char::is_lowercase);
        match out.last_mut() {
            Some(last) if join && !bullet && (continues || last.ends_with([',', '-'])) => {
                if last.ends_with('-') && continues {
                    last.pop();
                } else {
                    last.push(' ');
                }
                last.push_str(&line);
            }
            _ => out.push(line.clone()),
        }
        join = !line.ends_with(['.', '!', '?', ':', ';']);
    }
    out
}

const ABBREVIATIONS: [&str; 22] = [
    "e.g", "i.e", "dr", "mr", "mrs", "ms", "prof", "fig", "eq", "vs", "etc", "cf", "no", "st",
    "approx", "vol", "pp", "ch", "sec", "al", "a.m", "p.m",
];

/// Cut a line into sentences, leaving "3.14", "e.g." and "Dr. Lee" whole.
pub fn sentences(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (k, &(i, c)) in chars.iter().enumerate() {
        if !matches!(c, '.' | '!' | '?' | '。' | '！' | '？') {
            continue;
        }
        let wide = matches!(c, '。' | '！' | '？');
        let end = i + c.len_utf8();
        let next = chars.get(k + 1).map(|x| x.1);
        if !wide && next.is_some_and(|n| !n.is_whitespace()) {
            continue;
        }
        if c == '.' {
            let word = line[start..i]
                .rsplit(char::is_whitespace)
                .next()
                .unwrap_or("");
            let word = word.trim_start_matches('(').to_lowercase();
            let initial = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
            if ABBREVIATIONS.contains(&word.as_str()) || (initial && next.is_some()) {
                continue;
            }
        }
        push_trimmed(&mut out, &line[start..end]);
        start = end;
    }
    push_trimmed(&mut out, &line[start..]);
    out
}

fn push_trimmed(out: &mut Vec<String>, s: &str) {
    let s = s.trim();
    if s.chars().any(char::is_alphanumeric) {
        out.push(s.to_owned());
    }
}

/// A line without its bullet, heading or check-box mark.
pub fn bare(line: &str) -> &str {
    let mut s = line.trim();
    loop {
        let t = ["[ ]", "[x]", "[X]"].iter().find_map(|m| s.strip_prefix(m));
        let t = t.unwrap_or_else(|| s.trim_start_matches(['-', '*', '•', '#', '→', '>']));
        // The kind of a call-out: `[!note]`.
        let t = match t.strip_prefix("[!").and_then(|t| t.split_once(']')) {
            Some((_, rest)) => rest,
            None => t,
        };
        let t = t.trim_start();
        if t.len() == s.len() {
            return s;
        }
        s = t;
    }
}

// ------------------------------------------------------------------------------------------------
// Words
// ------------------------------------------------------------------------------------------------

const STOP_WORDS: &str = " a about above actually after again all also am an and any are as at be \
because been before being below between both but by can could did do does doing done down during \
each even every few first for from further get gets give given go goes going got had has have \
having he her here hers him his how i if in into is it its itself just kind know last let like lot \
made make makes many may me mean might more most much must my need new next no nor not now of off \
okay on once one only onto or other our out over own per please put really right said same say \
says see she should so some something still such sure take than that the their them then there \
these they thing things think this those through to today too two under until up us use used uses \
using very want was way we well were what when where which while who whom why will with within \
without would yes yet you your ";

fn stop_word(w: &str) -> bool {
    STOP_WORDS.split_ascii_whitespace().any(|s| s == w)
}

/// Strip the endings that make two forms of one word look different.
fn stem(word: &str) -> String {
    let w = word.strip_suffix("'s").unwrap_or(word);
    for (end, with) in [
        ("ies", "y"),
        ("sses", "ss"),
        ("ations", "ate"),
        ("ation", "ate"),
        ("ing", ""),
        ("edly", ""),
        ("ed", ""),
        ("ly", ""),
        ("es", ""),
        ("s", ""),
    ] {
        if let Some(root) = w.strip_suffix(end)
            && root.chars().count() >= 3
            && !(end == "s" && root.ends_with(['s', 'u', 'i']))
        {
            let root = format!("{root}{with}");
            return root.strip_suffix('e').unwrap_or(&root).to_owned();
        }
    }
    w.strip_suffix('e')
        .filter(|r| r.len() >= 3)
        .unwrap_or(w)
        .to_owned()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'))
        .map(|w| w.trim_matches(['\'', '-']))
        .filter(|w| !w.is_empty())
}

/// The words that carry meaning, reduced to their stems.
fn keywords(text: &str) -> Vec<String> {
    words(text)
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() >= 3 || w.chars().any(|c| !c.is_ascii()))
        .filter(|w| !stop_word(w))
        .map(|w| stem(&w))
        .collect()
}

fn frequencies(items: &[Passage]) -> HashMap<String, f32> {
    let mut n = HashMap::new();
    for p in items {
        for w in keywords(&p.text) {
            *n.entry(w).or_insert(0.0) += 1.0;
        }
    }
    n
}

/// How much a line says about the subject of the whole text.
fn weight(text: &str, freq: &HashMap<String, f32>) -> f32 {
    let keys: HashSet<String> = keywords(text).into_iter().collect();
    if keys.len() < 3 {
        return 0.0;
    }
    let sum: f32 = keys
        .iter()
        .map(|k| freq.get(k).map_or(0.0, |f| (1.0 + f).ln()))
        .sum();
    let mut w = sum / (keys.len() as f32).powf(0.55);
    let low = text.to_lowercase();
    if [
        "important",
        "key ",
        "therefore",
        "in summary",
        "remember",
        "main ",
        "because",
    ]
    .iter()
    .any(|m| low.contains(m))
    {
        w *= 1.25;
    }
    if text.ends_with('?') {
        w *= 0.4;
    }
    w
}

/// The share of `a`'s keywords that also occur in `b`.
fn overlap(a: &[String], b: &HashSet<String>) -> f32 {
    let hits = a.iter().filter(|w| b.contains(*w)).count();
    hits as f32 / a.len().max(1) as f32
}

/// The `n` most telling lines, without two that say the same, in reading order.
fn best_lines<'a>(
    items: &[&'a Passage],
    freq: &HashMap<String, f32>,
    n: usize,
) -> Vec<&'a Passage> {
    let mut left: Vec<(usize, f32, Vec<String>)> = items
        .iter()
        .enumerate()
        .map(|(i, p)| (i, weight(bare(&p.text), freq), keywords(&p.text)))
        .filter(|(_, w, _)| *w > 0.0)
        .collect();
    left.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut seen: Vec<HashSet<String>> = Vec::new();
    let mut picked = Vec::new();
    for (i, _, keys) in left {
        if picked.len() >= n {
            break;
        }
        if seen.iter().any(|s| overlap(&keys, s) > 0.6) {
            continue;
        }
        seen.push(keys.into_iter().collect());
        picked.push(i);
    }
    picked.sort_unstable();
    picked.into_iter().map(|i| items[i]).collect()
}

// ------------------------------------------------------------------------------------------------
// Terms and their meaning
// ------------------------------------------------------------------------------------------------

/// Read "Term: meaning", "Term – meaning" or "A term is a …" as a term and its meaning.
pub fn definition(line: &str) -> Option<(String, String)> {
    let line = bare(line).trim_end_matches('.');
    for sep in [": ", " – ", " — ", " - "] {
        if let Some((term, meaning)) = line.split_once(sep) {
            if let Some(found) = term_ok(term, meaning) {
                return Some(found);
            }
            break;
        }
    }
    let low = line.to_lowercase();
    if low.len() != line.len() {
        return None;
    }
    for verb in [
        " is defined as ",
        " are defined as ",
        " refers to ",
        " means ",
        " is called ",
    ] {
        if let Some(i) = low.find(verb) {
            return term_ok(&line[..i], &line[i + verb.len()..]);
        }
    }
    for verb in [" is ", " are "] {
        if let Some(i) = low.find(verb) {
            let meaning = &line[i + verb.len()..];
            let first = words(meaning).next().unwrap_or("").to_lowercase();
            if matches!(first.as_str(), "a" | "an" | "the" | "any" | "when" | "one") {
                return term_ok(&line[..i], meaning);
            }
        }
    }
    None
}

fn term_ok(term: &str, meaning: &str) -> Option<(String, String)> {
    let mut term = term
        .trim()
        .trim_start_matches(|c: char| !c.is_alphanumeric());
    for article in ["The ", "A ", "An ", "the ", "a ", "an "] {
        term = term.strip_prefix(article).unwrap_or(term);
    }
    let meaning = meaning.trim();
    let first = words(term).next()?.to_lowercase();
    let refused = [
        "note",
        "notes",
        "todo",
        "action",
        "due",
        "deadline",
        "homework",
        "example",
        "examples",
        "http",
        "https",
        "warning",
        "tip",
        "question",
        "answer",
        "speaker",
        "there",
        "here",
        "question",
        "important",
        "remember",
        "see",
        "hint",
        "exam",
        "result",
        "results",
        "status",
    ];
    let fine = (1..=5).contains(&words(term).count())
        && term.chars().any(char::is_alphabetic)
        && !term.contains([',', '.', '?', '(', '|', '='])
        && !words(term)
            .skip(1)
            .any(|w| matches!(w, "is" | "are" | "was" | "were" | "has" | "have"))
        && !stop_word(&first)
        && !refused.contains(&first.as_str())
        && words(meaning).count() >= 2;
    fine.then(|| (term.to_owned(), meaning.to_owned()))
}

fn definitions(items: &[Passage]) -> Vec<(String, String, Place)> {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter_map(|p| definition(&p.text).map(|(t, m)| (t, m, p.place)))
        .filter(|(t, _, _)| seen.insert(t.to_lowercase()))
        .collect()
}

// ------------------------------------------------------------------------------------------------
// Smart notes
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Topic {
    pub title: String,
    pub points: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SmartNotes {
    pub main_points: Vec<Passage>,
    pub topics: Vec<Topic>,
    pub terms: Vec<(String, String)>,
    pub tasks: Vec<ActionItem>,
}

impl SmartNotes {
    pub fn is_empty(&self) -> bool {
        self.main_points.is_empty() && self.terms.is_empty() && self.tasks.is_empty()
    }

    pub fn markdown(&self, title: &str) -> String {
        let mut md = format!("# {title}\n");
        let mut list = |head: &str, lines: Vec<String>| {
            if !lines.is_empty() {
                md.push_str(&format!("\n## {head}\n\n{}\n", lines.join("\n")));
            }
        };
        let points = self.main_points.iter();
        list(
            "Main points",
            points.map(|p| format!("- {}", bare(&p.text))).collect(),
        );
        for t in &self.topics {
            list(
                &t.title,
                t.points.iter().map(|p| format!("- {p}")).collect(),
            );
        }
        let terms = self.terms.iter();
        list(
            "Terms",
            terms.map(|(t, m)| format!("- **{t}**: {m}")).collect(),
        );
        let tasks = self.tasks.iter();
        list(
            "To do",
            tasks.map(|t| format!("- [ ] {}", t.title)).collect(),
        );
        md
    }
}

fn is_heading(p: &Passage) -> bool {
    let raw = p.text.trim();
    let n = words(raw).count();
    raw.starts_with('#')
        || ((1..=7).contains(&n)
            && !raw.ends_with(['.', '!', '?', ',', ';'])
            && !raw.starts_with(['-', '*', '•', '[', '→'])
            && raw.chars().next().is_some_and(char::is_uppercase)
            && !raw.contains(": ")
            && !matches!(p.place, Place::Recording { .. }))
}

pub fn smart_notes(items: &[Passage], today: NaiveDate) -> SmartNotes {
    let freq = frequencies(items);
    let (headings, body): (Vec<&Passage>, Vec<&Passage>) =
        items.iter().partition(|p| is_heading(p));
    let points: Vec<&Passage> = body
        .iter()
        .copied()
        .filter(|p| !bare(&p.text).to_lowercase().starts_with("see "))
        .collect();
    let n = (points.len() / 6).clamp(3, 8);
    let mut topics: Vec<(String, Vec<&Passage>)> = Vec::new();
    for p in items {
        if is_heading(p) {
            topics.push((bare(&p.text).trim_end_matches(':').to_owned(), Vec::new()));
        } else if let Some(t) = topics.last_mut() {
            t.1.push(p);
        }
    }
    let topics = topics
        .into_iter()
        .filter(|(_, lines)| !lines.is_empty() && !headings.is_empty())
        .take(12)
        .map(|(title, lines)| {
            let best = best_lines(&lines, &freq, 3);
            let best = if best.is_empty() {
                lines.into_iter().take(2).collect()
            } else {
                best
            };
            Topic {
                title,
                points: best.iter().map(|p| bare(&p.text).to_owned()).collect(),
            }
        })
        .collect();
    let terms = definitions(items).into_iter();
    SmartNotes {
        main_points: best_lines(&points, &freq, n).into_iter().cloned().collect(),
        topics,
        terms: terms.take(20).map(|(t, m, _)| (t, m)).collect(),
        tasks: action_items(items, today),
    }
}

/// What was said in the recordings but is not in the notes.
pub fn missing_points(items: &[Passage]) -> Vec<Passage> {
    let (spoken, written): (Vec<&Passage>, Vec<&Passage>) = items
        .iter()
        .partition(|p| matches!(p.place, Place::Recording { .. }));
    let known: HashSet<String> = written.iter().flat_map(|p| keywords(&p.text)).collect();
    let freq = frequencies(items);
    let new: Vec<&Passage> = spoken
        .into_iter()
        .filter(|p| {
            let keys = keywords(&p.text);
            keys.len() >= 3 && overlap(&keys, &known) < 0.6
        })
        .collect();
    let n = (new.len() / 3).clamp(3, 15);
    best_lines(&new, &freq, n).into_iter().cloned().collect()
}

// ------------------------------------------------------------------------------------------------
// Things to do
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ActionItem {
    pub title: String,
    pub date: Option<NaiveDate>,
    pub place: Place,
}

/// A date anywhere in a sentence.
pub fn find_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let low: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| ",.;!?()".contains(c))
                .to_lowercase()
        })
        .collect();
    (0..low.len()).find_map(|i| {
        // "sat" and "march" are also ordinary words; a weekday needs a small word in front.
        let (day, taken) = crate::engine::calendar::read_day(&low[i..], today)?;
        let sure = taken > 1
            || low[i].len() > 4
            || (i > 0
                && matches!(
                    low[i - 1].as_str(),
                    "by" | "on" | "next" | "this" | "due" | "until" | "before"
                ));
        sure.then_some(day)
    })
}

pub fn action_items(items: &[Passage], today: NaiveDate) -> Vec<ActionItem> {
    const START: [&str; 12] = [
        "todo",
        "to do",
        "action",
        "submit ",
        "hand in ",
        "send ",
        "email ",
        "prepare ",
        "finish ",
        "read chapter",
        "bring ",
        "book ",
    ];
    const INSIDE: [&str; 13] = [
        " need to ",
        " needs to ",
        " have to ",
        " must ",
        "don't forget",
        "do not forget",
        "remember to ",
        "make sure to ",
        "follow up",
        "is due",
        "are due",
        "due by",
        "deadline",
    ];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in items {
        let raw = p.text.trim();
        let line = bare(raw);
        let low = format!(" {}", line.to_lowercase());
        let marks = raw.trim_start_matches(['-', '*', '•', ' ']);
        if is_heading(p)
            || marks.starts_with("[x]")
            || marks.starts_with("[X]")
            || line.ends_with('?')
        {
            continue;
        }
        let n = words(line).count();
        let asked = marks.starts_with("[ ]")
            || START.iter().any(|s| low[1..].starts_with(s))
            || (n >= 4 && INSIDE.iter().any(|s| low.contains(s)))
            || low.starts_with(" due ");
        if !asked || !(2..=40).contains(&n) {
            continue;
        }
        let mut title = line;
        for tag in ["todo", "to do", "action", "due", "deadline"] {
            if low[1..].starts_with(tag)
                && let Some(rest) = line
                    .get(tag.len()..)
                    .and_then(|r| r.trim_start().strip_prefix(':'))
            {
                title = rest.trim();
            }
        }
        let title: String = title.trim_end_matches('.').chars().take(140).collect();
        if !title.is_empty() && seen.insert(title.to_lowercase()) {
            out.push(ActionItem {
                date: find_date(line, today),
                title,
                place: p.place,
            });
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------
// Quiz
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    #[default]
    Medium,
    Hard,
}

#[derive(Clone, Debug)]
pub struct Question {
    pub prompt: String,
    /// Empty when the answer has to be typed.
    pub choices: Vec<String>,
    pub answer: String,
    /// The line of the notes that holds the answer.
    pub source: String,
    pub place: Place,
}

impl Question {
    /// Whether `given` is right. Case, accents of typing such as extra spaces and one wrong letter
    /// in a long word do not matter.
    pub fn accepts(&self, given: &str) -> bool {
        let tidy = |s: &str| words(s).map(stem_lower).collect::<Vec<_>>().join(" ");
        let (a, b) = (tidy(&self.answer), tidy(given));
        a == b || (a.chars().count() >= 6 && one_letter_apart(&a, &b))
    }
}

fn stem_lower(w: &str) -> String {
    stem(&w.to_lowercase())
}

fn one_letter_apart(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[head..], &b[head..]);
    match (ra, rb) {
        ([_, x @ ..], [_, y @ ..]) => x == y || x == rb || ra == y,
        _ => ra.len() + rb.len() <= 1,
    }
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// Make up to `count` questions from the notes. Wrong choices are other terms from the same notes,
/// so there are fewer questions, or none, when the notes hold too little.
pub fn quiz(items: &[Passage], level: Difficulty, count: usize, seed: u64) -> Vec<Question> {
    let mut dice = Dice(seed);
    let defs = definitions(items);
    let freq = frequencies(items);
    let terms: Vec<String> = defs.iter().map(|d| d.0.clone()).collect();
    let choices_n = if level == Difficulty::Easy { 3 } else { 4 };
    let mut out = Vec::new();

    for (term, meaning, place) in &defs {
        let mut wrong: Vec<String> = terms.iter().filter(|t| *t != term).cloned().collect();
        dice.shuffle(&mut wrong);
        wrong.truncate(choices_n - 1);
        // The term must not be given away by its own meaning.
        let hidden = blank(meaning, term);
        let typed = level == Difficulty::Hard;
        if !typed && wrong.len() < 2 {
            continue;
        }
        let mut choices = wrong;
        choices.push(term.clone());
        dice.shuffle(&mut choices);
        out.push(Question {
            prompt: format!("Which term fits this? “{hidden}”"),
            choices: if typed { Vec::new() } else { choices },
            answer: term.clone(),
            source: format!("{term}: {meaning}"),
            place: *place,
        });
    }

    if level != Difficulty::Easy || out.len() < count {
        // Leave out the most telling word of a sentence.
        let mut common: Vec<String> = Vec::new();
        for p in items {
            for w in words(&p.text) {
                let known = freq.get(&stem_lower(w)).copied().unwrap_or(0.0);
                if w.chars().count() >= 5
                    && known >= 2.0
                    && !stop_word(&w.to_lowercase())
                    && !common.iter().any(|c| stem_lower(c) == stem_lower(w))
                {
                    common.push(w.to_owned());
                }
            }
        }
        for p in items {
            let line = bare(&p.text);
            if is_heading(p)
                || line.ends_with('?')
                || definition(line).is_some()
                || line.to_lowercase().starts_with("see ")
                || !(6..=32).contains(&words(line).count())
            {
                continue;
            }
            let Some(answer) = words(line)
                .filter(|w| common.iter().any(|c| stem_lower(c) == stem_lower(w)))
                .max_by_key(|w| w.chars().count())
            else {
                continue;
            };
            let mut wrong: Vec<String> = common
                .iter()
                .filter(|c| {
                    let key = stem_lower(c);
                    key != stem_lower(answer) && !words(line).any(|w| stem_lower(w) == key)
                })
                .map(|c| same_case(c, answer))
                .collect();
            dice.shuffle(&mut wrong);
            wrong.truncate(choices_n - 1);
            let typed = level == Difficulty::Hard;
            if !typed && wrong.len() < 2 {
                continue;
            }
            let mut choices = wrong;
            choices.push(answer.to_owned());
            dice.shuffle(&mut choices);
            out.push(Question {
                prompt: blank(line, answer),
                choices: if typed { Vec::new() } else { choices },
                answer: answer.to_owned(),
                source: line.to_owned(),
                place: p.place,
            });
        }
    }
    dice.shuffle(&mut out);
    let mut used = HashSet::new();
    out.retain(|q| used.insert(q.answer.to_lowercase()));
    out.truncate(count);
    out
}

fn same_case(word: &str, like: &str) -> String {
    let upper = like.chars().next().is_some_and(char::is_uppercase);
    let mut c = word.chars();
    match c.next() {
        Some(f) if upper => f.to_uppercase().chain(c).collect(),
        Some(f) if !word.chars().skip(1).any(char::is_uppercase) => {
            f.to_lowercase().chain(c).collect()
        }
        _ => word.to_owned(),
    }
}

/// `text` with every form of `term` replaced by a gap.
fn blank(text: &str, term: &str) -> String {
    let keys: Vec<String> = words(term)
        .filter(|w| !stop_word(&w.to_lowercase()))
        .map(stem_lower)
        .collect();
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(|c: char| c.is_alphanumeric()) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '\''))
            .unwrap_or(rest.len());
        if keys.contains(&stem_lower(&rest[..end])) {
            out.push_str("_____");
        } else {
            out.push_str(&rest[..end]);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

// ------------------------------------------------------------------------------------------------
// Questions about the notes
// ------------------------------------------------------------------------------------------------

/// The lines that answer `question` best, best first. Empty when the notes do not mention it.
pub fn ask(items: &[Passage], question: &str, n: usize) -> Vec<Passage> {
    let mut wanted = keywords(question);
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() {
        return Vec::new();
    }
    let lines: Vec<Vec<String>> = items.iter().map(|p| keywords(&p.text)).collect();
    let average = lines.iter().map(Vec::len).sum::<usize>() as f32 / lines.len().max(1) as f32;
    let rarity: Vec<f32> = wanted
        .iter()
        .map(|w| {
            let with = lines.iter().filter(|l| l.contains(w)).count() as f32;
            ((lines.len() as f32 - with + 0.5) / (with + 0.5) + 1.0).ln()
        })
        .collect();
    let low = question.to_lowercase();
    let about = |w: &str| words(&low).any(|x| x == w);
    let mut scored: Vec<(f32, usize)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let mut score = 0.0;
            let mut hits = 0;
            for (w, rare) in wanted.iter().zip(&rarity) {
                let tf = line.iter().filter(|x| *x == w).count() as f32;
                if tf > 0.0 {
                    hits += 1;
                    let long = 0.25 + 0.75 * line.len() as f32 / average.max(1.0);
                    score += rare * tf * 2.2 / (tf + 1.2 * long);
                }
            }
            if hits == 0 || (wanted.len() >= 3 && hits == 1) {
                return None;
            }
            score *= 0.5 + hits as f32 / wanted.len() as f32;
            let text = &items[i].text;
            let digits = text.chars().any(|c| c.is_ascii_digit());
            if (about("when") || about("many") || about("much")) && digits {
                score *= 1.4;
            }
            if (about("what") || about("define")) && definition(text).is_some() {
                score *= 1.5;
            }
            if about("why") && text.to_lowercase().contains("because") {
                score *= 1.5;
            }
            if is_heading(&items[i]) || text.ends_with('?') {
                score *= 0.35;
            }
            Some((score, i))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let top = scored.first().map_or(0.0, |s| s.0);
    let mut seen = HashSet::new();
    scored
        .into_iter()
        .filter(|(s, i)| *s >= top * 0.35 && seen.insert(items[*i].text.to_lowercase()))
        .take(n)
        .map(|(_, i)| items[i].clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "Cell respiration\n\
        Mitochondria: the part of the cell that makes most of its ATP\n\
        Glycolysis is the breakdown of glucose into pyruvate.\n\
        Ribosome: the machine that builds proteins from amino acids\n\
        Enzyme: a protein that speeds up a reaction\n\
        The electron transport chain needs oxygen because oxygen takes the electrons at the end.\n\
        Glucose gives about 30 molecules of ATP when oxygen is present.\n\
        [ ] Read chapter 7 by Friday\n\
        Dr. Lee said the value is 3.14, e.g. for a circle. That is all.\n";

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
    }

    #[test]
    fn sentences_keep_numbers_and_abbreviations_whole() {
        assert_eq!(
            sentences("Dr. Lee said 3.14, e.g. for a circle. That is all. J. Smith left"),
            [
                "Dr. Lee said 3.14, e.g. for a circle.",
                "That is all.",
                "J. Smith left"
            ]
        );
        assert_eq!(
            unwrap_lines("The cell mem-\nbrane keeps water\nout.\nNext line\n- a point"),
            [
                "The cell membrane keeps water out.",
                "Next line",
                "- a point"
            ]
        );
    }

    #[test]
    fn terms_are_read_and_ordinary_sentences_are_not() {
        let d = definition("- Entropy is a measure of disorder.").unwrap();
        assert_eq!(d, ("Entropy".into(), "a measure of disorder".into()));
        for no in [
            "It is a nice day",
            "Lecture at 10:30",
            "TODO: write the report now",
            "This means trouble for us",
            "See https://example.com/a",
        ] {
            assert_eq!(definition(no), None, "{no}");
        }
    }

    #[test]
    fn smart_notes_hold_terms_topics_and_tasks_from_the_text() {
        let items = passages_of_text(NOTES);
        let s = smart_notes(&items, day());
        assert!(s.terms.iter().any(|t| t.0 == "Mitochondria"));
        assert!(s.terms.iter().any(|t| t.0 == "Glycolysis"));
        assert_eq!(s.topics[0].title, "Cell respiration");
        assert_eq!(s.tasks.len(), 1);
        assert_eq!(s.tasks[0].date, NaiveDate::from_ymd_opt(2026, 12, 25));
        let md = s.markdown("Biology");
        assert!(md.contains("- [ ] Read chapter 7 by Friday"));
        for p in &s.main_points {
            assert!(NOTES.contains(bare(&p.text)), "invented: {}", p.text);
        }
        assert!(smart_notes(&[], day()).is_empty());
    }

    #[test]
    fn only_points_absent_from_the_notes_are_missing() {
        let clip = Uuid::new_v4();
        let cue = |s: u64, text: &str| Cue {
            start_ms: s * 1000,
            end_ms: s * 1000 + 900,
            text: text.into(),
            ..Cue::default()
        };
        let mut items = passages_of_text(NOTES);
        push_cues(
            &mut items,
            clip,
            &[
                cue(5, "Glycolysis is the breakdown of glucose"),
                cue(9, "into pyruvate. The Krebs cycle happens"),
                cue(12, "inside the matrix and releases carbon dioxide."),
            ],
        );
        let gaps = missing_points(&items);
        assert_eq!(gaps.len(), 1);
        assert!(gaps[0].text.starts_with("The Krebs cycle"));
        assert_eq!(gaps[0].place, Place::Recording { clip, ms: 9000 });
    }

    #[test]
    fn quizzes_use_only_the_notes_and_never_show_the_answer() {
        let items = passages_of_text(NOTES);
        for level in [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard] {
            let q = quiz(&items, level, 10, 7);
            assert!(q.len() >= 3, "{level:?}: {}", q.len());
            for q in &q {
                assert!(NOTES.to_lowercase().contains(&q.answer.to_lowercase()));
                assert!(!q.prompt.contains(&q.answer), "{}", q.prompt);
                assert_eq!(q.choices.is_empty(), level == Difficulty::Hard);
                assert!(q.accepts(&q.answer.to_uppercase()));
                for c in q.choices.iter().filter(|c| **c != q.answer) {
                    assert!(NOTES.to_lowercase().contains(&c.to_lowercase()), "{c}");
                    assert!(!q.accepts(c), "{c} for {}", q.answer);
                }
            }
        }
        assert!(quiz(&passages_of_text("Hello there"), Difficulty::Easy, 5, 1).is_empty());
    }

    #[test]
    fn typing_slips_are_forgiven_but_other_words_are_not() {
        assert!(one_letter_apart("glycolysis", "glycolisis"));
        assert!(one_letter_apart("glycolysis", "glycolysi"));
        assert!(one_letter_apart("glycolysis", "glycollysis"));
        assert!(!one_letter_apart("glycolysis", "glycogen"));
    }

    #[test]
    fn questions_find_the_line_that_answers_them() {
        let items = passages_of_text(NOTES);
        let a = ask(&items, "What do mitochondria do?", 3);
        assert!(a[0].text.starts_with("Mitochondria:"));
        let a = ask(
            &items,
            "Why does the electron transport chain need oxygen?",
            3,
        );
        assert!(a[0].text.contains("because oxygen"));
        assert!(ask(&items, "Who won the world cup?", 3).is_empty());
        assert!(ask(&items, "what is it", 3).is_empty());
    }

    #[test]
    fn tasks_need_a_reason_and_find_their_date() {
        let t = |s: &str| action_items(&passages_of_text(s), day());
        assert_eq!(
            t("Submit the report by 5 January.")[0].date,
            NaiveDate::from_ymd_opt(2027, 1, 5)
        );
        assert_eq!(t("TODO: call Sam")[0].title, "call Sam");
        assert!(t("The cat sat on the mat. Is it due?\n[x] Old thing done").is_empty());
        assert_eq!(find_date("the cat sat on the mat", day()), None);
        assert_eq!(
            find_date("on sat we meet", day()),
            NaiveDate::from_ymd_opt(2026, 12, 26)
        );
    }

    #[test]
    fn a_page_is_read_without_its_markup() {
        let page = "# Cells\n> [!warning] The **fluid mosaic** is [[Membrane|a model]] of ==membranes==.\n\
                    ```rust\nlet x = 1;\n```\n|---|---|\n- [ ] Read `chapter` 4 by tomorrow\n\
                    See [[Lab]] for the results of the last experiment.\n";
        let p = passages_of_text(page);
        let got: Vec<&str> = p.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(got[0], "# Cells");
        assert_eq!(bare(got[1]), "The fluid mosaic is a model of membranes.");
        assert_eq!(got[2], "- [ ] Read chapter 4 by tomorrow");
        assert_eq!(got.len(), 4);
        let day = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let notes = smart_notes(&p, day);
        assert!(notes.main_points.iter().all(|p| !p.text.starts_with("See")));
        assert_eq!(notes.tasks.len(), 1);
    }
}
