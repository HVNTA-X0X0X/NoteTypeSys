//! The rules of one language and the matcher.
//!
//! Our own rules (`data/own`) are written like this:
//!
//! ```text
//! group phrases
//! rule en.modal_of
//! say After "could" the word is "have", not "of".
//! match could|should <of> !course => have
//! ```
//!
//! An element of a pattern reads one token:
//! - `word` or `a|b|c`: one of these words, in any case. `%name` is a list from a `list` line
//! - `!a|b`: anything but these, also the edge of the sentence
//! - `[NPL/VB+low-JJ]`: a token with one of the classes before, all after `+` and none after `-`;
//!   words may follow directly, `[word]!und|oder`
//! - `^` the start of a sentence, `$` its end, `x?` may be missing
//!
//! `<` and `>` enclose what is replaced, else it is the whole match. Replacements are separated by
//! ` / `. `$1` is the first element, `$1.base` a form of it, `_` stands for nothing and `~` keeps
//! the case as it is written.
//!
//! Lines that start with `p`, `x` and `f` are made by `tools/grammar/convert.py`: patterns,
//! exceptions to the pattern before them, and phrases for scripts without spaces.
//!
//! A pattern is tried only where the rarest of its words stands, and with a limit on the steps, so
//! the time is linear in the length of the text.

use crate::lexicon::{Form, Lexicon};
use crate::regex::Regex;
use crate::token::{Token, Tokens, class};
use crate::{Group, Lang};
use std::collections::{HashMap, HashSet};

pub struct RuleInfo {
    pub id: &'static str,
    pub group: Group,
    /// Why, in the language of the text.
    pub say: &'static str,
}

/// One condition on a token.
#[derive(Default, Debug)]
struct Test {
    words: Vec<u32>,
    /// The words in their exact case, if it matters.
    exact: Vec<&'static str>,
    regex: Option<Regex>,
    case: bool,
    not: bool,
    any: u32,
    all: u32,
    none: u32,
    end: bool,
    /// Reads the edge of the sentence too.
    edge: bool,
    /// The end of the sentence is one of the words: `gut|$`.
    or_end: bool,
}

#[derive(Default, Debug)]
struct Element {
    test: Test,
    /// Exceptions: the token itself, the one before, the one after.
    except: Vec<(i8, Test)>,
    /// So many tokens may stand between this element and the next one.
    skip: usize,
    least: u8,
    most: u8,
}

#[derive(Clone, Debug)]
enum Part {
    Text(&'static str),
    Word(u8, Option<Form>),
}

struct Replacement {
    parts: Vec<Part>,
    verbatim: bool,
}

struct Pattern {
    rule: u16,
    elements: Vec<Element>,
    start: bool,
    /// The first and last replaced element.
    mark: (u8, u8),
    replacements: Vec<Replacement>,
    /// The element that is looked up, and how many tokens may stand before it.
    anchor: usize,
    before: (usize, usize),
    /// Where one of these matches, this pattern does not.
    except: std::ops::Range<usize>,
}

struct Phrase {
    rule: u16,
    whole: &'static str,
    /// The replaced part of it, in bytes.
    mark: (usize, usize),
    to: Vec<&'static str>,
    except: Vec<&'static str>,
}

#[derive(Default)]
pub struct Scratch {
    spans: Vec<(usize, usize)>,
    exc_spans: Vec<(usize, usize)>,
    regex: crate::regex::Scratch,
}

/// One finding of a pattern, before it is tidied.
pub struct Hit {
    pub rule: u16,
    pub start: usize,
    pub end: usize,
    pub to: Vec<String>,
}

pub struct Pack {
    pub rules: Vec<RuleInfo>,
    vocabulary: HashMap<&'static str, u32>,
    patterns: Vec<Pattern>,
    exceptions: Vec<Pattern>,
    waiting: Vec<Vec<u32>>,
    phrases: Vec<Phrase>,
    /// Phrases by their first two characters.
    phrase_at: HashMap<(char, char), Vec<u32>>,
    /// Words that never stand twice in a row.
    pub double: HashSet<&'static str>,
    pub lexicon: Lexicon,
    pub lists: HashMap<&'static str, Vec<&'static str>>,
}

type Made<T> = Result<T, String>;

const SKIP_ALL: usize = 40;

impl Pack {
    /// Reads the rules of a language. Lines that cannot be read are returned, a test sees to it that
    /// there are none.
    pub fn read(text: &'static str, lang: Lang) -> (Self, Vec<String>) {
        let mut pack = Self {
            rules: crate::checks::rules(),
            vocabulary: HashMap::new(),
            patterns: Vec::new(),
            exceptions: Vec::new(),
            waiting: vec![Vec::new()],
            phrases: Vec::new(),
            phrase_at: HashMap::new(),
            double: HashSet::new(),
            lexicon: Lexicon::of(lang),
            lists: HashMap::new(),
        };
        let mut group = Group::Phrases;
        let mut bad = Vec::new();
        for line in text.lines() {
            let (key, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
            let rule = (pack.rules.len() - 1) as u16;
            let made = match key {
                "" | "#" => Ok(()),
                "list" => {
                    let (name, words) = rest.split_once(' ').unwrap_or((rest, ""));
                    pack.lists
                        .entry(name)
                        .or_default()
                        .extend(words.split_whitespace());
                    Ok(())
                }
                "double" => {
                    pack.double.extend(rest.split_whitespace());
                    Ok(())
                }
                "group" => Group::ALL
                    .into_iter()
                    .find(|g| g.name() == rest)
                    .map(|g| group = g)
                    .ok_or("group".into()),
                "rule" => {
                    pack.rules.push(RuleInfo {
                        id: rest,
                        group,
                        say: "",
                    });
                    Ok(())
                }
                "say" => {
                    pack.rules[rule as usize].say = rest;
                    Ok(())
                }
                "explain" => {
                    let (id, say) = rest.split_once(' ').unwrap_or((rest, ""));
                    let r = pack.rules.iter_mut().find(|r| r.id == id);
                    r.map(|r| r.say = say).ok_or("no such rule".into())
                }
                "match" => pack.own(rest, rule),
                "p" | "x" => pack.converted(rest, rule, key == "x"),
                "f" => pack.phrase(rest, rule),
                _ => Err("unknown line".into()),
            };
            if let Err(e) = made {
                bad.push(format!("{e}: {line}"));
            }
        }
        pack.index(&mut bad);
        (pack, bad)
    }

    fn id(&mut self, word: &'static str) -> u32 {
        let next = self.vocabulary.len() as u32 + 1;
        *self.vocabulary.entry(word).or_insert(next)
    }

    fn own(&mut self, line: &'static str, rule: u16) -> Made<()> {
        let (left, right) = line.split_once("=>").ok_or("no =>")?;
        let mut elements: Vec<Element> = Vec::new();
        let (mut start, mut from, mut to) = (false, None, None);
        for mut word in left.split_whitespace() {
            if word == "^" {
                start = true;
                continue;
            }
            if let Some(rest) = word.strip_prefix('<') {
                from = Some(elements.len());
                word = rest;
            }
            if let Some(rest) = word.strip_suffix('>') {
                to = Some(elements.len());
                word = rest;
            }
            let mut e = Element {
                least: 1,
                most: 1,
                ..Default::default()
            };
            if word.len() > 1 && word.ends_with('?') {
                e.least = 0;
                word = &word[..word.len() - 1];
            }
            if word == "$" {
                e.test.end = true;
                elements.push(e);
                continue;
            }
            let t = &mut e.test;
            if let Some(rest) = word.strip_prefix('[') {
                let (inside, after) = rest.split_once(']').ok_or("no ]")?;
                word = after;
                let (mut into, mut at) = (0, 0);
                for (i, c) in inside
                    .char_indices()
                    .filter(|(_, c)| "/+-".contains(*c))
                    .chain([(inside.len(), ' ')])
                {
                    if i > at {
                        let bits = crate::lexicon::class_of(&inside[at..i]).ok_or("class")?;
                        *[&mut t.any, &mut t.all, &mut t.none][into] |= bits;
                    }
                    at = i + 1;
                    match c {
                        '+' => into = 1,
                        '-' => into = 2,
                        _ => {}
                    }
                }
            } else {
                t.edge = word.starts_with('!');
            }
            if word.len() > 1 && word.starts_with('!') {
                t.not = true;
                word = &word[1..];
            }
            for w in word.split('|').filter(|w| !w.is_empty()) {
                if let Some(name) = w.strip_prefix('%') {
                    for w in self.lists.get(name).ok_or("list")?.clone() {
                        e.test.words.push(self.id(w));
                    }
                } else if w == "$" {
                    e.test.or_end = true;
                } else {
                    e.test.words.push(self.id(w));
                }
            }
            elements.push(e);
        }
        let mut replacements = Vec::new();
        for one in right.split(" / ") {
            let one = one.trim();
            let verbatim = one.starts_with('~');
            let mut rest = one.trim_start_matches('~');
            let mut parts = Vec::new();
            if rest == "_" {
                rest = "";
            }
            while let Some(at) = rest.find('$') {
                if at > 0 {
                    parts.push(Part::Text(&rest[..at]));
                }
                let number: u8 = rest
                    .get(at + 1..at + 2)
                    .and_then(|d| d.parse().ok())
                    .ok_or("$")?;
                rest = &rest[at + 2..];
                let form = Form::NAMES
                    .iter()
                    .find_map(|(name, f)| rest.strip_prefix(name).map(|r| (r, *f)));
                if let Some((r, _)) = form {
                    rest = r;
                }
                parts.push(Part::Word(number - 1, form.map(|f| f.1)));
            }
            if !rest.is_empty() {
                parts.push(Part::Text(rest));
            }
            replacements.push(Replacement { parts, verbatim });
        }
        let last = elements.iter().rposition(|e| !e.test.end).ok_or("empty")?;
        let from = from.unwrap_or(0);
        let mark = (
            from as u8,
            to.unwrap_or(if from == 0 { last } else { from }) as u8,
        );
        self.add(rule, elements, start, mark, replacements, false)
    }

    fn converted(&mut self, line: &'static str, rule: u16, exception: bool) -> Made<()> {
        let (left, right) = line.split_once("\t=>").unwrap_or((line, ""));
        let mut elements = Vec::new();
        let (mut start, mut from, mut to) = (false, None, None);
        for mut word in left.split('\t') {
            if word == "^" {
                start = true;
                continue;
            }
            if let Some(rest) = word.strip_prefix('<') {
                from = Some(elements.len());
                word = rest;
            }
            if let Some(rest) = word.strip_suffix('>') {
                to = Some(elements.len());
                word = rest;
            }
            let mut e = Element {
                least: 1,
                most: 1,
                ..Default::default()
            };
            for spec in word.split('¦') {
                let (flags, body) = spec.split_once(':').ok_or("no :")?;
                let mut t = Test::default();
                let mut scope = None;
                let mut kind = 't';
                let mut flags = flags.chars().peekable();
                while let Some(f) = flags.next() {
                    let mut number = || {
                        let mut n = None;
                        while let Some(d) = flags.peek().and_then(|c| c.to_digit(10)) {
                            n = Some(n.unwrap_or(0) * 10 + d as usize);
                            flags.next();
                        }
                        n.unwrap_or(SKIP_ALL).min(SKIP_ALL)
                    };
                    match f {
                        'w' | 'r' | 't' => kind = f,
                        'c' => t.case = true,
                        'n' => t.not = true,
                        'a' => t.none |= class::TIGHT,
                        'b' => t.all |= class::TIGHT,
                        'e' => t.end = true,
                        'k' => e.skip = number(),
                        'm' => e.least = number() as u8,
                        'M' => e.most = number() as u8,
                        'x' => scope = Some(0),
                        'P' => scope = Some(-1),
                        'N' => scope = Some(1),
                        _ => return Err(format!("flag {f}")),
                    }
                }
                match kind {
                    'w' => {
                        for w in body.split('|') {
                            if t.case {
                                t.exact.push(w);
                                let low: &'static str = if w.chars().any(char::is_uppercase) {
                                    w.to_lowercase().leak()
                                } else {
                                    w
                                };
                                t.words.push(self.id(low));
                            } else {
                                t.words.push(self.id(w));
                            }
                        }
                    }
                    'r' => t.regex = Some(Regex::new(body)?),
                    _ => {}
                }
                match scope {
                    Some(s) => e.except.push((s, t)),
                    None => e.test = t,
                }
            }
            elements.push(e);
        }
        let mut replacements = Vec::new();
        for one in right.split('\t').skip(1) {
            let mut parts = Vec::new();
            let mut rest = one;
            while let Some((text, more)) = rest.split_once('{') {
                if !text.is_empty() {
                    parts.push(Part::Text(text));
                }
                let (inside, after) = more.split_once('}').ok_or("no }")?;
                let (number, form) = inside.split_once(':').unwrap_or((inside, ""));
                let number: u8 = number.parse().map_err(|_| "number")?;
                let form = match form {
                    "" => None,
                    "U" => Some(Form::Upper),
                    "l" => Some(Form::Lower),
                    "A" => Some(Form::AllUpper),
                    "a" => Some(Form::AllLower),
                    _ => return Err("form".into()),
                };
                parts.push(Part::Word(number.checked_sub(1).ok_or("number")?, form));
                rest = after;
            }
            if !rest.is_empty() {
                parts.push(Part::Text(rest));
            }
            replacements.push(Replacement {
                parts,
                verbatim: false,
            });
        }
        let last = elements.len().checked_sub(1).ok_or("empty")?;
        let mark = (from.unwrap_or(0) as u8, to.unwrap_or(last) as u8);
        self.add(rule, elements, start, mark, replacements, exception)
    }

    fn add(
        &mut self,
        rule: u16,
        elements: Vec<Element>,
        start: bool,
        mark: (u8, u8),
        replacements: Vec<Replacement>,
        exception: bool,
    ) -> Made<()> {
        let words = replacements.iter().flat_map(|r| &r.parts);
        if words
            .into_iter()
            .any(|p| matches!(p, Part::Word(n, _) if *n as usize >= elements.len()))
        {
            return Err("no such element".into());
        }
        let at = self.exceptions.len();
        let pattern = Pattern {
            rule,
            elements,
            start,
            mark,
            replacements,
            anchor: 0,
            before: (0, 0),
            except: at..at,
        };
        if exception {
            // It counts for every pattern of its rule written so far.
            self.exceptions.push(pattern);
            for p in self
                .patterns
                .iter_mut()
                .rev()
                .take_while(|p| p.rule == rule)
            {
                p.except.end = at + 1;
            }
        } else {
            self.patterns.push(pattern);
        }
        Ok(())
    }

    /// `before<tab>wrong<tab>after<tab>right...`, `!text` among the last ones is an exception.
    fn phrase(&mut self, line: &'static str, rule: u16) -> Made<()> {
        let mut it = line.split('\t');
        let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) else {
            return Err("phrase".into());
        };
        if b.is_empty() {
            return Err("empty wrong phrase".into());
        }
        // Most have nothing around them, then the line itself can be kept.
        let whole: &'static str = if a.is_empty() && c.is_empty() {
            b
        } else {
            format!("{a}{b}{c}").leak()
        };
        let mut key = whole.chars();
        let key = (
            key.next().ok_or("empty")?,
            key.next().ok_or("one character")?,
        );
        let (mut to, mut except) = (Vec::new(), Vec::new());
        for one in it {
            match one.strip_prefix('!') {
                Some(e) => except.push(e),
                None => to.push(one),
            }
        }
        self.phrase_at
            .entry(key)
            .or_default()
            .push(self.phrases.len() as u32);
        self.phrases.push(Phrase {
            rule,
            whole,
            mark: (a.len(), a.len() + b.len()),
            to,
            except,
        });
        Ok(())
    }

    /// Chooses the word that each pattern waits for: the one that the fewest patterns name.
    fn index(&mut self, bad: &mut Vec<String>) {
        self.waiting = vec![Vec::new(); self.vocabulary.len() + 1];
        let mut named = vec![0u32; self.waiting.len()];
        for t in self
            .patterns
            .iter()
            .flat_map(|p| &p.elements)
            .map(|e| &e.test)
        {
            for &w in t.words.iter().filter(|_| !t.not) {
                named[w as usize] += 1;
            }
        }
        for (n, p) in self.patterns.iter_mut().enumerate() {
            let mut before = (0, 0);
            let mut best: Option<(u32, usize, (usize, usize))> = None;
            for (i, e) in p.elements.iter().enumerate() {
                if !e.test.not && !e.test.words.is_empty() && e.least > 0 {
                    let cost: u32 = e.test.words.iter().map(|&w| named[w as usize]).sum();
                    let cost = cost * (before.1 - before.0 + 1) as u32;
                    if best.is_none_or(|(c, ..)| cost < c) {
                        best = Some((cost, i, before));
                    }
                }
                before.0 += e.least as usize;
                before.1 += e.most as usize + e.skip;
            }
            match best {
                Some((_, anchor, before)) => {
                    (p.anchor, p.before) = (anchor, before);
                    for &w in &p.elements[anchor].test.words {
                        if self.waiting[w as usize].last() != Some(&(n as u32)) {
                            self.waiting[w as usize].push(n as u32);
                        }
                    }
                }
                None => bad.push(format!(
                    "no word to look for: {}",
                    self.rules[p.rule as usize].id
                )),
            }
        }
    }

    /// Gives every token its number and its classes.
    pub fn tag(&self, tokens: &mut Tokens) {
        for i in 0..tokens.list.len() {
            let t = tokens.list[i];
            if t.is(class::OPAQUE) {
                continue;
            }
            let low = tokens.low(&t);
            let id = self.vocabulary.get(low).copied().unwrap_or(0);
            let tags = if t.is(class::WORD) {
                self.lexicon.tags(low)
            } else {
                0
            };
            tokens.list[i].id = id;
            tokens.list[i].tags |= tags;
        }
    }

    pub fn has_phrases(&self) -> bool {
        !self.phrases.is_empty()
    }

    /// Looks for phrases in scripts without spaces.
    pub fn search_phrases(&self, text: &str, off: &HashSet<String>, out: &mut Vec<Hit>) {
        let mut it = text.char_indices().peekable();
        while let Some((at, a)) = it.next() {
            let Some(&(_, b)) = it.peek() else { break };
            for &n in self.phrase_at.get(&(a, b)).into_iter().flatten() {
                let p = &self.phrases[n as usize];
                if !text[at..].starts_with(p.whole) || off.contains(self.rules[p.rule as usize].id)
                {
                    continue;
                }
                let (start, end) = (at + p.mark.0, at + p.mark.1);
                let excepted = p.except.iter().any(|e| {
                    // The exception stands over the replaced part.
                    let mut from = start.saturating_sub(e.len());
                    while !text.is_char_boundary(from) {
                        from += 1;
                    }
                    let mut to = (end + e.len()).min(text.len());
                    while !text.is_char_boundary(to) {
                        to -= 1;
                    }
                    text[from..to]
                        .match_indices(e)
                        .any(|(i, _)| from + i < end && from + i + e.len() > start)
                });
                if !excepted {
                    out.push(Hit {
                        rule: p.rule,
                        start,
                        end,
                        to: p.to.iter().map(|s| s.to_string()).collect(),
                    });
                }
            }
        }
    }

    /// Reusable scratch buffers for pattern matching and regex evaluation.
    pub fn search(
        &self,
        s: &Sentence<'_>,
        off: &HashSet<String>,
        scratch: &mut Scratch,
        out: &mut Vec<Hit>,
    ) {
        let Scratch {
            spans,
            exc_spans,
            regex,
        } = scratch;
        for (at, token) in s.list.iter().enumerate() {
            if token.id == 0 {
                continue;
            }
            let mut last = None;
            for &n in &self.waiting[token.id as usize] {
                let p = &self.patterns[n as usize];
                if p.before.0 > at + 1 {
                    continue;
                }
                for before in p.before.0..=p.before.1.min(at + 1) {
                    let from = at as isize - before as isize;
                    if p.start && from != 0 && from != s.first_word as isize
                        || !p.reads(s, from, Some(at), spans, regex)
                    {
                        continue;
                    }
                    // Several patterns of a rule often read the same place.
                    let Some((a, b)) = p.marked(spans, s.list.len()) else {
                        continue;
                    };
                    if last == Some((p.rule, a, b))
                        || off.contains(self.rules[p.rule as usize].id)
                        || self.excepted(p, s, (a, b), exc_spans, regex)
                    {
                        break;
                    }
                    let (start, end) = (s.list[a].range().start, s.list[b - 1].range().end);
                    let to: Vec<String> = p
                        .replacements
                        .iter()
                        .filter_map(|r| self.write(r, s, spans, a))
                        .collect();
                    if to.is_empty() && !p.replacements.is_empty() {
                        break;
                    }
                    last = Some((p.rule, a, b));
                    out.push(Hit {
                        rule: p.rule,
                        start,
                        end,
                        to,
                    });
                    break;
                }
            }
        }
    }

    fn excepted(
        &self,
        p: &Pattern,
        s: &Sentence<'_>,
        mark: (usize, usize),
        spans: &mut Vec<(usize, usize)>,
        rx: &mut crate::regex::Scratch,
    ) -> bool {
        self.exceptions[p.except.clone()].iter().any(|x| {
            // An exception may start before the mark, but not far.
            let most: usize = x.elements.iter().map(|e| e.most as usize + e.skip).sum();
            (mark.0.saturating_sub(most)..mark.1).any(|from| {
                (!x.start || from == 0 || from == s.first_word)
                    && x.reads(s, from as isize, None, spans, rx)
                    && spans.iter().any(|&(a, b)| a < mark.1 && b > mark.0)
            })
        })
    }

    fn write(
        &self,
        r: &Replacement,
        s: &Sentence<'_>,
        spans: &[(usize, usize)],
        first: usize,
    ) -> Option<String> {
        let mut to = String::new();
        for part in &r.parts {
            match part {
                Part::Text(t) => to.push_str(t),
                Part::Word(n, form) => {
                    let (a, b) = *spans.get(*n as usize)?;
                    if a < b && b <= s.list.len() {
                        let word = &s.text[s.list[a].range().start..s.list[b - 1].range().end];
                        match form {
                            None => to.push_str(word),
                            Some(f) => to.push_str(&self.lexicon.inflect(word, *f)?),
                        }
                    }
                }
            }
        }
        if s.list[first].is(class::CAP) && !r.verbatim {
            to = crate::lexicon::upper_first(&to);
        }
        Some(to)
    }

    pub fn rule(&self, id: &str) -> u16 {
        self.rules
            .iter()
            .position(|r| r.id == id)
            .unwrap_or_else(|| panic!("rule {id}")) as u16
    }
}

/// The tokens of one sentence.
pub struct Sentence<'a> {
    pub text: &'a str,
    pub tokens: &'a Tokens,
    pub list: &'a [Token],
    /// The first token that is a word.
    pub first_word: usize,
}

impl<'a> Sentence<'a> {
    pub fn low(&self, i: usize) -> &'a str {
        self.list.get(i).map_or("", |t| self.tokens.low(t))
    }

    pub fn word(&self, i: usize) -> &'a str {
        self.list.get(i).map_or("", |t| &self.text[t.range()])
    }

    pub fn has(&self, i: usize, class: u32) -> bool {
        self.list.get(i).is_some_and(|t| t.is(class))
    }
}

impl Test {
    fn reads(&self, s: &Sentence<'_>, at: isize, rx: &mut crate::regex::Scratch) -> bool {
        let len = s.list.len() as isize;
        let ends = |at: isize| {
            at == len
                || at < len
                    && at >= len - 2
                    && matches!(s.low(at as usize), "." | "!" | "?" | "\u{2026}" | "。")
        };
        if self.or_end && ends(at) {
            return true;
        }
        if self.end && self.words.is_empty() && self.regex.is_none() {
            return ends(at);
        }
        if at < 0 || at >= len {
            return self.edge;
        }
        let t = &s.list[at as usize];
        if self.any != 0 && t.tags & self.any == 0
            || t.tags & self.all != self.all
            || t.tags & self.none != 0
            || t.is(class::OPAQUE) && !self.edge
            || self.end && at != len - 1
        {
            return false;
        }
        let word = if !self.words.is_empty() {
            self.words.contains(&t.id)
                && (self.exact.is_empty() || self.exact.contains(&&s.text[t.range()]))
        } else if let Some(r) = &self.regex {
            r.reads_with(
                if self.case {
                    &s.text[t.range()]
                } else {
                    s.tokens.low(t)
                },
                rx,
            )
        } else {
            return !self.not;
        };
        word != self.not
    }
}

impl Element {
    fn reads(&self, s: &Sentence<'_>, at: isize, rx: &mut crate::regex::Scratch) -> bool {
        self.test.reads(s, at, rx)
            && !self
                .except
                .iter()
                .any(|(scope, t)| *scope != 1 && t.reads(s, at + isize::from(*scope), rx))
    }
}

impl Pattern {
    /// Reads the sentence from there. `spans` are the tokens that each element took.
    fn reads(
        &self,
        s: &Sentence<'_>,
        from: isize,
        through: Option<usize>,
        spans: &mut Vec<(usize, usize)>,
        rx: &mut crate::regex::Scratch,
    ) -> bool {
        spans.clear();
        let mut steps = 600;
        self.step(s, 0, from, through, spans, rx, &mut steps)
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        &self,
        s: &Sentence<'_>,
        n: usize,
        at: isize,
        through: Option<usize>,
        spans: &mut Vec<(usize, usize)>,
        rx: &mut crate::regex::Scratch,
        steps: &mut u32,
    ) -> bool {
        let Some(e) = self.elements.get(n) else {
            return true;
        };
        // Out of steps: no finding is better than a long wait.
        if *steps == 0 {
            return false;
        }
        *steps -= 1;
        // The word that was looked up must be the one that is read.
        if n == self.anchor && through.is_some_and(|t| t as isize != at) {
            return false;
        }
        let mut count = 0;
        while count < e.most as isize && e.reads(s, at + count, rx) {
            count += 1;
        }
        while count >= e.least as isize {
            let end = at + count;
            let place = |i: isize| i.clamp(0, s.list.len() as isize) as usize;
            spans.push((place(at), place(end)));
            for gap in 0..=e.skip as isize {
                if end + gap > s.list.len() as isize {
                    break;
                }
                if e.except
                    .iter()
                    .any(|(scope, t)| *scope == 1 && t.reads(s, end + gap, rx))
                {
                    break;
                }
                if self.step(s, n + 1, end + gap, through, spans, rx, steps) {
                    return true;
                }
            }
            spans.pop();
            count -= 1;
        }
        false
    }

    fn marked(&self, spans: &[(usize, usize)], len: usize) -> Option<(usize, usize)> {
        let marked = &spans[self.mark.0 as usize..=self.mark.1 as usize];
        let a = marked.iter().find(|s| s.0 < s.1)?.0;
        let b = marked.iter().rev().find(|s| s.0 < s.1)?.1;
        (b <= len).then_some((a, b))
    }
}
