//! Native Rust real-time local Autocorrect Engine for NoteTypeSys v0.7 (Meboki Deep Parity).
//!
//! Architecture fused from Meboki's precision-first proofreading pipeline and re-engineered for
//! zero-allocation hot-path Rust execution:
//! - Sentence-cached `AutocorrectPipeline` (in-memory only, zero disk persistence).
//! - Precision-first `CodeDetector` (strong/weak line heuristics so code, JSON, LaTeX & logs are untouched).
//! - Zero-regex `ProtectedTokens` scanner (fenced/inline code, `$math$`, `[[wikilinks]]`, URLs, emails,
//!   `@mentions`, `#tags`, paths, `snake_case`, `camelCase`).
//! - Bidirectional US <-> UK `SpellingVariant` guard (`colour`/`color`, `organise`/`organize`, etc.).
//! - Direct O(1) typo table, then the closest common word by Damerau-Levenshtein distance. A word in
//!   the 115,000 word list is never touched, and neither are sentences in another language + English grammar/article rules (`a apple` -> `an apple`, `they was` -> `they were`,
//!   repeated words, spacing, standalone `i`).

use rustc_hash::{FxHashMap, FxHashSet};
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnglishVariant {
    Us,
    Uk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheckLevel {
    Light,
    Standard,
    Thorough,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FixCategory {
    Spelling,
    Grammar,
    Punctuation,
}

impl FixCategory {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Spelling => "Spelling",
            Self::Grammar => "Grammar",
            Self::Punctuation => "Punctuation",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CheckOptions {
    pub enabled: bool,
    pub variant: EnglishVariant,
    pub level: CheckLevel,
    pub casual: bool,
    pub protect_tokens: bool,
    pub language: Option<notesys_grammar::Lang>,
    pub swiss: bool,
}

impl Default for CheckOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            variant: EnglishVariant::Us,
            level: CheckLevel::Standard,
            casual: false,
            protect_tokens: true,
            language: None,
            swiss: false,
        }
    }
}

impl CheckOptions {
    /// Document language is a hint, not a forced choice for mixed-language paragraphs.
    pub fn for_document(mut self, language: Option<&str>) -> Self {
        self.language = language.and_then(notesys_grammar::Lang::from_code);
        self.swiss = language
            .is_some_and(|s| s.eq_ignore_ascii_case("de-CH") || s.eq_ignore_ascii_case("de_CH"));
        self
    }
}

static AC_ENABLED: AtomicBool = AtomicBool::new(true);
static AC_UK_VARIANT: AtomicBool = AtomicBool::new(false);
static AC_LEVEL: AtomicU8 = AtomicU8::new(1);
static AC_CASUAL: AtomicBool = AtomicBool::new(false);

pub fn global_options() -> CheckOptions {
    CheckOptions {
        enabled: AC_ENABLED.load(Relaxed),
        variant: if AC_UK_VARIANT.load(Relaxed) {
            EnglishVariant::Uk
        } else {
            EnglishVariant::Us
        },
        level: match AC_LEVEL.load(Relaxed) {
            0 => CheckLevel::Light,
            2 => CheckLevel::Thorough,
            _ => CheckLevel::Standard,
        },
        casual: AC_CASUAL.load(Relaxed),
        protect_tokens: true,
        language: None,
        swiss: false,
    }
}

pub fn set_global_options(opts: CheckOptions) {
    AC_ENABLED.store(opts.enabled, Relaxed);
    AC_UK_VARIANT.store(opts.variant == EnglishVariant::Uk, Relaxed);
    AC_LEVEL.store(
        match opts.level {
            CheckLevel::Light => 0,
            CheckLevel::Standard => 1,
            CheckLevel::Thorough => 2,
        },
        Relaxed,
    );
    AC_CASUAL.store(opts.casual, Relaxed);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFix {
    pub range: Range<usize>,
    pub original: String,
    pub replacement: String,
    pub category: FixCategory,
    pub reason: &'static str,
}

// ============================================================================
// 1. Precision-First Code Detector
// ============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeVerdict {
    pub code_chars: usize,
    pub total_chars: usize,
    pub code_lines: usize,
    pub lines: usize,
    pub strong_lines: usize,
}

impl CodeVerdict {
    #[inline]
    pub fn is_code(self) -> bool {
        if self.lines == 0 || self.total_chars == 0 {
            return false;
        }
        let min_strong = if self.lines == 1 { 1 } else { 2 };
        self.strong_lines >= min_strong
            && self.code_chars >= 24
            && self.code_chars * 10 >= self.total_chars * 4
            && self.code_lines * 2 >= self.lines
    }
}

pub fn detect_code(text: &str) -> CodeVerdict {
    let mut v = CodeVerdict::default();
    let mut in_fence = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        v.lines += 1;
        v.total_chars += line.len();
        if line.starts_with("```") {
            in_fence = !in_fence;
            v.strong_lines += 1;
            v.code_lines += 1;
            v.code_chars += line.len();
            continue;
        }
        if in_fence || is_strong_code_line(line) {
            v.strong_lines += 1;
            v.code_lines += 1;
            v.code_chars += line.len();
        } else if is_weak_code_line(line) {
            v.code_lines += 1;
            v.code_chars += line.len();
        }
    }
    v
}

fn is_strong_code_line(l: &str) -> bool {
    l.starts_with("//")
        || l.starts_with("#include")
        || l.starts_with("use ")
        || l.starts_with("fn ")
        || l.starts_with("pub fn ")
        || l.starts_with("struct ")
        || l.starts_with("impl ")
        || l.starts_with("import ")
        || l.starts_with("export ")
        || l.starts_with("const ")
        || l.starts_with("let ")
        || l.starts_with("def ")
        || l.starts_with("class ")
        || l.starts_with("SELECT ")
        || l.starts_with("$ ")
        || l.ends_with('{')
        || l == "}"
        || l == "};"
        || l == "});"
        || (l.starts_with('"') && l.contains("\": "))
        || (l.starts_with('<') && l.ends_with('>') && !l.contains(' '))
}

fn is_weak_code_line(l: &str) -> bool {
    if l.ends_with('.') && l.split_whitespace().count() >= 5 {
        return false;
    }
    l.ends_with(';') || l.contains("->") || l.contains("::") || l.contains("=>")
}

// ============================================================================
// 2. Protected Token Scanner (Zero-Regex Linear Pass)
// ============================================================================

pub fn protected_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut i = 0;

    while i < n {
        if i + 3 <= n && &bytes[i..i + 3] == b"```" {
            let start = i;
            i += 3;
            i = if let Some(rel) = text[i..].find("```") {
                i + rel + 3
            } else {
                n
            };
            ranges.push(start..i);
            continue;
        }
        if bytes[i] == b'`' {
            let start = i;
            i += 1;
            while i < n && bytes[i] != b'`' && bytes[i] != b'\n' {
                i += 1;
            }
            if i < n && bytes[i] == b'`' {
                i += 1;
                ranges.push(start..i);
            }
            continue;
        }
        if bytes[i] == b'$' {
            let dbl = i + 1 < n && bytes[i + 1] == b'$';
            let delim = if dbl { "$$" } else { "$" };
            let start = i;
            let body = i + delim.len();
            if body < n
                && let Some(rel) = text[body..].find(delim)
            {
                let end = body + rel + delim.len();
                if dbl || !text[body..body + rel].contains('\n') {
                    ranges.push(start..end);
                    i = end;
                    continue;
                }
            }
        }
        if i + 2 <= n && &bytes[i..i + 2] == b"[[" {
            let start = i;
            if let Some(rel) = text[i + 2..].find("]]") {
                i = i + 2 + rel + 2;
                ranges.push(start..i);
                continue;
            }
        }
        i += 1;
    }

    let mut tok_start = None;
    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = tok_start.take()
                && is_protected_token(&text[s..idx])
            {
                ranges.push(s..idx);
            }
        } else if tok_start.is_none() {
            tok_start = Some(idx);
        }
    }
    if let Some(s) = tok_start
        && is_protected_token(&text[s..])
    {
        ranges.push(s..n);
    }
    ranges.sort_unstable_by_key(|r| r.start);
    ranges
}

fn is_protected_token(raw: &str) -> bool {
    let tok = raw.trim_matches(|c: char| {
        matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '"' | '\''
        )
    });
    if tok.len() < 2 {
        return false;
    }
    let low = tok.to_ascii_lowercase();
    if low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("www.")
        || low.starts_with("ftp://")
        || tok.starts_with('@')
        || tok.starts_with('#')
        || tok.starts_with("~/")
        || tok.starts_with("./")
        || tok.starts_with('/')
    {
        return true;
    }
    if let Some(at) = tok.find('@')
        && at > 0
        && tok[at + 1..].contains('.')
    {
        return true;
    }
    if tok.contains('_')
        || (tok.contains('/')
            && tok
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-~".contains(c)))
    {
        return true;
    }
    let mut seen_lower = false;
    for ch in tok.chars().skip(1) {
        if ch.is_ascii_lowercase() {
            seen_lower = true;
        } else if ch.is_ascii_uppercase() && seen_lower {
            return true;
        }
    }
    if let Some((_, ext)) = tok.rsplit_once('.')
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "rs" | "ts"
                | "tsx"
                | "js"
                | "py"
                | "swift"
                | "md"
                | "json"
                | "toml"
                | "yaml"
                | "pdf"
                | "docx"
                | "svg"
                | "png"
                | "com"
                | "org"
                | "io"
                | "dev"
                | "ch"
        )
    {
        return true;
    }
    false
}

#[inline]
fn touches_protected(range: &Range<usize>, protected: &[Range<usize>]) -> bool {
    protected
        .iter()
        .any(|p| p.start < range.end && range.start < p.end)
}

// ============================================================================
// 3. Bidirectional US <-> UK SpellingVariant Guard
// ============================================================================

const UK_US_STEMS: &[(&str, &str)] = &[
    ("grey", "gray"),
    ("colour", "color"),
    ("favour", "favor"),
    ("honour", "honor"),
    ("labour", "labor"),
    ("neighbour", "neighbor"),
    ("behaviour", "behavior"),
    ("centre", "center"),
    ("metre", "meter"),
    ("litre", "liter"),
    ("theatre", "theater"),
    ("organis", "organiz"),
    ("recognis", "recogniz"),
    ("realis", "realiz"),
    ("programme", "program"),
    ("cheque", "check"),
    ("tyre", "tire"),
    ("aluminium", "aluminum"),
    ("defence", "defense"),
    ("offence", "offense"),
    ("licence", "license"),
    ("practis", "practic"),
    ("maths", "math"),
    ("artefact", "artifact"),
    ("judgement", "judgment"),
    ("ageing", "aging"),
    ("fulfil", "fulfill"),
    ("learnt", "learned"),
    ("spelt", "spelled"),
    ("cancelled", "canceled"),
    ("travelled", "traveled"),
    ("modelling", "modeling"),
];

pub fn is_variant_pair(a: &str, b: &str) -> bool {
    let (la, lb) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    if la == lb {
        return true;
    }
    UK_US_STEMS.iter().any(|&(uk, us)| {
        (la.starts_with(uk) && lb.starts_with(us)) || (la.starts_with(us) && lb.starts_with(uk))
    })
}

// ============================================================================
// 4. Typo Table, Word List and Closest Common Word
// ============================================================================

const TYPO_TABLE: &[(&str, &str)] = &[
    ("teh", "the"),
    ("hte", "the"),
    ("adn", "and"),
    ("nad", "and"),
    ("taht", "that"),
    ("thta", "that"),
    ("wiht", "with"),
    ("wtih", "with"),
    ("waht", "what"),
    ("whta", "what"),
    ("becuase", "because"),
    ("becasue", "because"),
    ("beacuse", "because"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("recieving", "receiving"),
    ("acheive", "achieve"),
    ("acheived", "achieved"),
    ("seperate", "separate"),
    ("seperated", "separated"),
    ("definately", "definitely"),
    ("definatly", "definitely"),
    ("occured", "occurred"),
    ("occuring", "occurring"),
    ("occurence", "occurrence"),
    ("untill", "until"),
    ("thier", "their"),
    ("freind", "friend"),
    ("wierd", "weird"),
    ("beleive", "believe"),
    ("belive", "believe"),
    ("adress", "address"),
    ("accomodate", "accommodate"),
    ("begining", "beginning"),
    ("calender", "calendar"),
    ("commitee", "committee"),
    ("concious", "conscious"),
    ("enviroment", "environment"),
    ("enviromental", "environmental"),
    ("existance", "existence"),
    ("foriegn", "foreign"),
    ("goverment", "government"),
    ("grammer", "grammar"),
    ("independant", "independent"),
    ("knowlege", "knowledge"),
    ("knoweldge", "knowledge"),
    ("langauge", "language"),
    ("languge", "language"),
    ("maintenence", "maintenance"),
    ("neccessary", "necessary"),
    ("necesary", "necessary"),
    ("noticable", "noticeable"),
    ("parrallel", "parallel"),
    ("persistant", "persistent"),
    ("posession", "possession"),
    ("priviledge", "privilege"),
    ("pronounciation", "pronunciation"),
    ("publically", "publicly"),
    ("realy", "really"),
    ("refered", "referred"),
    ("relevent", "relevant"),
    ("rythm", "rhythm"),
    ("succesful", "successful"),
    ("sucessful", "successful"),
    ("suprise", "surprise"),
    ("tommorow", "tomorrow"),
    ("tomorow", "tomorrow"),
    ("truely", "truly"),
    ("wether", "whether"),
    ("writting", "writing"),
    ("documnet", "document"),
    ("docuemnt", "document"),
    ("notebok", "notebook"),
    ("chemestry", "chemistry"),
    ("physiks", "physics"),
    ("mathemathics", "mathematics"),
    ("thermodinamics", "thermodynamics"),
    ("algoritm", "algorithm"),
    ("algorithim", "algorithm"),
    ("equasion", "equation"),
    ("didnt", "didn't"),
    ("dont", "don't"),
    ("doesnt", "doesn't"),
    ("cant", "can't"),
    ("wont", "won't"),
    ("isnt", "isn't"),
    ("arent", "aren't"),
    ("wasnt", "wasn't"),
    ("werent", "weren't"),
    ("shouldnt", "shouldn't"),
    ("wouldnt", "wouldn't"),
    ("couldnt", "couldn't"),
    ("havent", "haven't"),
    ("hasnt", "hasn't"),
    ("im", "I'm"),
    ("ive", "I've"),
    ("youre", "you're"),
    ("theyre", "they're"),
    ("udn", "und"),
    ("dieseer", "dieser"),
    ("nciht", "nicht"),
    ("nihct", "nicht"),
    ("wiederr", "wieder"),
    ("vieleicht", "vielleicht"),
    ("standart", "Standard"),
];

/// 115,000 English words, American and British, from SCOWL. Sorted, one per line; a digit after a
/// word says how common it is (1 is the most common). Words without a digit are known but rare, so
/// they are never suggested.
static WORDS_Z: &[u8] = include_bytes!("../../assets/words/english.z");

struct Lexicon {
    text: String,
    /// Where each line starts, in the order of the words.
    starts: Vec<u32>,
    /// The common words by first letter, with their digit.
    common: [Vec<(u32, u8)>; 26],
}

impl Lexicon {
    fn get() -> &'static Self {
        static WORDS: OnceLock<Lexicon> = OnceLock::new();
        WORDS.get_or_init(|| {
            let mut text = String::with_capacity(1_300_000);
            let read = std::io::Read::read_to_string(
                &mut flate2::read::ZlibDecoder::new(WORDS_Z),
                &mut text,
            );
            debug_assert!(read.is_ok(), "the word list is damaged");
            let mut starts = Vec::with_capacity(120_000);
            let mut common: [Vec<(u32, u8)>; 26] = Default::default();
            let mut at = 0u32;
            for line in text.lines() {
                let bytes = line.as_bytes();
                if let (Some(first), Some(rank @ b'1'..=b'3')) = (bytes.first(), bytes.last()) {
                    common[usize::from(first - b'a')].push((starts.len() as u32, *rank));
                }
                starts.push(at);
                at += line.len() as u32 + 1;
            }
            Self {
                text,
                starts,
                common,
            }
        })
    }

    fn word(&self, i: u32) -> &str {
        let start = self.starts[i as usize] as usize;
        let end = self
            .starts
            .get(i as usize + 1)
            .map_or(self.text.len(), |&next| next as usize - 1);
        self.text[start..end].trim_end_matches(|c: char| c.is_ascii_digit())
    }

    fn contains(&self, word: &str) -> bool {
        self.starts
            .binary_search_by(|&at| {
                let line = &self.text.as_bytes()[at as usize..];
                let end = line
                    .iter()
                    .position(|b| b.is_ascii_digit() || *b == b'\n')
                    .unwrap_or(line.len());
                line[..end].cmp(word.as_bytes())
            })
            .is_ok()
    }

    /// Whether `low` is a word, or is put together from words by the usual rules.
    fn knows(&self, low: &str) -> bool {
        let base = low.strip_suffix("'s").unwrap_or(low).trim_matches('\'');
        base.len() < 2
            || self.contains(base)
            || is_inflection(base, |w| w.len() >= 3 && self.contains(w))
            || PREFIXES.iter().any(|p| {
                base.strip_prefix(p)
                    .is_some_and(|w| w.len() >= 4 && self.contains(w))
            })
            // "notetaking", "heatmap"
            || (4..base.len().saturating_sub(3))
                .any(|i| base.is_char_boundary(i) && self.contains(&base[..i]) && self.contains(&base[i..]))
    }
}

const PREFIXES: &[&str] = &[
    "non", "re", "un", "anti", "micro", "macro", "multi", "sub", "super", "inter", "intra", "pre",
    "post", "over", "under", "semi", "hyper", "hypo", "photo", "electro", "thermo", "bio", "geo",
    "nano", "co", "de", "dis", "mis",
];

/// Zero-allocation stack Damerau-Levenshtein distance for words up to 47 ASCII bytes.
#[inline]
fn damerau_levenshtein(a: &[u8], b: &[u8]) -> usize {
    let (m, n) = (a.len(), b.len());
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    if m.abs_diff(n) > 2 || m >= 48 || n >= 48 {
        return 99;
    }
    let mut prev2 = [0usize; 48];
    let mut prev1 = [0usize; 48];
    let mut curr = [0usize; 48];
    for (j, cell) in prev1.iter_mut().enumerate().take(n + 1) {
        *cell = j;
    }
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(prev2[j - 2] + 1);
            }
            curr[j] = d;
        }
        prev2[..=n].copy_from_slice(&prev1[..=n]);
        prev1[..=n].copy_from_slice(&curr[..=n]);
    }
    prev1[n]
}

/// The common word that `low` was most likely meant to be. Precision first: a real word is never
/// touched, however rare, and a word that could have been two things equally well is left alone.
fn suggest_fuzzy(low: &str) -> Option<&'static str> {
    if low.len() < 5 || !low.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let words = Lexicon::get();
    if words.knows(low) {
        return None;
    }
    let max_dist = if low.len() >= 8 { 2 } else { 1 };
    let mut best: Option<(&'static str, (usize, u8))> = None;
    let mut tied = false;
    // The first letter is almost never the wrong one.
    for &(i, rank) in &words.common[usize::from(low.as_bytes()[0] - b'a')] {
        let cand = words.word(i);
        if cand.len().abs_diff(low.len()) > max_dist {
            continue;
        }
        let d = damerau_levenshtein(low.as_bytes(), cand.as_bytes());
        if d > max_dist {
            continue;
        }
        // Swapped or doubled letters are the usual slips, so they win over a changed letter.
        let slip = same_letters(low, cand);
        let score = (d * 2 + usize::from(!slip), rank);
        match best {
            Some((_, s)) if score > s => {}
            Some((_, s)) if score == s => tied = true,
            _ => {
                best = Some((cand, score));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(w, _)| w)
}

/// Whether both words use the same letters, counting neither order nor repetition.
fn same_letters(a: &str, b: &str) -> bool {
    let set = |s: &str| {
        s.bytes()
            .fold(0u32, |m, b| m | 1 << (b.to_ascii_lowercase() & 31))
    };
    set(a) == set(b)
}

/// Whether a sentence reads as English. In any other language nearly every word is unknown here,
/// and correcting it towards English would only do damage.
/// The slips in the typo table count as English: they are how English is written in a hurry.
fn reads_as_english(sentence: &str, slips: &FxHashMap<&str, &str>) -> bool {
    let words = Lexicon::get();
    let (mut known, mut all) = (0usize, 0usize);
    for w in sentence
        .split(|c: char| !c.is_alphabetic() && c != '\'')
        .filter(|w| w.len() > 1)
    {
        all += 1;
        let low = w.to_lowercase();
        known += usize::from(words.knows(&low) || (low.len() > 2 && slips.contains_key(&*low)));
    }
    all < 3 || known * 5 >= all * 3
}

/// Whether `low` is a regular plural, tense or adverb of a known word ("sentences", "planned",
/// "carries"). The dictionary lists base forms, so without this they get "corrected" to the base.
fn is_inflection(low: &str, known: impl Fn(&str) -> bool) -> bool {
    if ["s", "es", "d", "ed", "r", "er", "ing", "ly"]
        .iter()
        .any(|suffix| low.strip_suffix(suffix).is_some_and(&known))
    {
        return true;
    }
    if ["ies", "ied"]
        .iter()
        .any(|s| low.strip_suffix(s).is_some_and(|b| known(&format!("{b}y"))))
    {
        return true;
    }
    ["ed", "ing", "er"].iter().any(|suffix| {
        low.strip_suffix(suffix).is_some_and(|stem| {
            let b = stem.as_bytes();
            let doubled = b.len() > 1 && b[b.len() - 1] == b[b.len() - 2];
            (doubled && known(&stem[..stem.len() - 1])) || known(&format!("{stem}e"))
        })
    })
}

/// "an hour" and "a unit" go by the sound, not by the letter. Only the vowel letters are looked at:
/// a silent h is too rare to be worth a wrong hint.
fn starts_with_vowel_sound(word: &str) -> bool {
    let low = word.to_ascii_lowercase();
    if !low.starts_with(['a', 'e', 'i', 'o', 'u']) {
        return false;
    }
    let said_yoo = [
        "eu", "ew", "ubiq", "uk", "ur", "usa", "use", "usu", "uten", "uti", "uto", "one", "once",
    ]
    .iter()
    .any(|p| low.starts_with(p))
        && !["urb", "urg", "urn", "use'"]
            .iter()
            .any(|p| low.starts_with(p));
    // "unit", "uniform" and "universe", but "unimportant" and "uninteresting".
    let uni = low.starts_with("uni")
        && !["unim", "unin", "unid", "unig"]
            .iter()
            .any(|p| low.starts_with(p));
    !said_yoo && !uni
}

fn match_case(orig: &str, repl: &str) -> String {
    if orig.chars().all(|c| !c.is_alphabetic() || c.is_uppercase()) && orig.len() > 1 {
        return repl.to_uppercase();
    }
    if orig.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = repl.chars();
        if let Some(first) = chars.next() {
            let mut out = String::with_capacity(repl.len());
            for u in first.to_uppercase() {
                out.push(u);
            }
            out.push_str(chars.as_str());
            return out;
        }
    }
    repl.to_owned()
}

pub struct AutocorrectPipeline {
    pub options: CheckOptions,
    grammar: notesys_grammar::Checker,
    lexicon: FxHashMap<&'static str, &'static str>,
    ignored: FxHashSet<String>,
    sentence_cache: FxHashMap<(u64, u8, u8, bool), Vec<TextFix>>,
}

impl Default for AutocorrectPipeline {
    fn default() -> Self {
        let mut lexicon = FxHashMap::with_capacity_and_hasher(TYPO_TABLE.len(), Default::default());
        for &(k, v) in TYPO_TABLE {
            if k != v {
                lexicon.insert(k, v);
            }
        }
        Self {
            options: CheckOptions::default(),
            grammar: notesys_grammar::Checker::default(),
            lexicon,
            ignored: FxHashSet::default(),
            sentence_cache: FxHashMap::default(),
        }
    }
}

impl AutocorrectPipeline {
    #[inline]
    pub fn fingerprint(text: &str) -> u64 {
        Self::hash_str(text) ^ ((text.len() as u64).rotate_left(23))
    }

    #[inline]
    fn hash_str(s: &str) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in s.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x1000_0000_01b3);
        }
        h
    }

    pub fn check(&mut self, text: &str) -> Vec<TextFix> {
        if !self.options.enabled || text.trim().is_empty() || detect_code(text).is_code() {
            return Vec::new();
        }
        let protected = if self.options.protect_tokens {
            protected_ranges(text)
        } else {
            Vec::new()
        };
        let mut fixes = Vec::new();
        let var_code = match self.options.variant {
            EnglishVariant::Us => 0u8,
            EnglishVariant::Uk => 1u8,
        };
        let lvl_code = match self.options.level {
            CheckLevel::Light => 0u8,
            CheckLevel::Standard => 1u8,
            CheckLevel::Thorough => 2u8,
        };

        self.grammar.set_options(&notesys_grammar::Options {
            swiss: self.options.swiss,
            groups_off: if self.options.level == CheckLevel::Light {
                vec![
                    notesys_grammar::Group::Commas,
                    notesys_grammar::Group::Marks,
                    notesys_grammar::Group::Capitals,
                ]
            } else {
                Vec::new()
            },
            ..Default::default()
        });
        let mut offset = 0;
        for paragraph in text.split_inclusive('\n') {
            let lang = notesys_grammar::detect(paragraph, self.options.language);
            // Legacy spelling rules are English-only. Never impose English punctuation on other languages.
            if lang.is_none() || lang == Some(notesys_grammar::Lang::En) {
                let mut start = offset;
                for (i, c) in paragraph.char_indices() {
                    if matches!(c, '\n' | '.' | '!' | '?') {
                        let end = offset + i + c.len_utf8();
                        self.check_span(
                            text,
                            start..end,
                            var_code,
                            lvl_code,
                            &protected,
                            &mut fixes,
                        );
                        start = end;
                    }
                }
                let end = offset + paragraph.len();
                if start < end {
                    self.check_span(text, start..end, var_code, lvl_code, &protected, &mut fixes);
                }
            }
            if lang.is_some() && !detect_code(paragraph).is_code() {
                for finding in self
                    .grammar
                    .check(paragraph.trim_end_matches('\n'), self.options.language)
                    .iter()
                {
                    let range = offset + finding.range.start..offset + finding.range.end;
                    let Some(original) = text.get(range.clone()) else {
                        continue;
                    };
                    let Some(replacement) = finding.to.first() else {
                        continue;
                    };
                    if original == replacement
                        || touches_protected(&range, &protected)
                        || self.ignored.contains(&original.to_ascii_lowercase())
                        || fixes
                            .iter()
                            .rev()
                            .take_while(|f| f.range.end > offset)
                            .any(|f| f.range.start < range.end && range.start < f.range.end)
                    {
                        continue;
                    }
                    let category = match finding.group {
                        notesys_grammar::Group::Marks | notesys_grammar::Group::Commas => {
                            FixCategory::Punctuation
                        }
                        notesys_grammar::Group::Spelling => FixCategory::Spelling,
                        _ => FixCategory::Grammar,
                    };
                    fixes.push(TextFix {
                        range,
                        original: original.to_owned(),
                        replacement: replacement.clone(),
                        category,
                        reason: if finding.say.is_empty() {
                            category.label()
                        } else {
                            finding.say
                        },
                    });
                }
            }
            offset += paragraph.len();
        }
        fixes.sort_by_key(|fix| (fix.range.start, fix.range.end));
        if self.sentence_cache.len() > 2048 {
            self.sentence_cache.clear();
        }
        fixes
    }

    fn check_span(
        &mut self,
        full: &str,
        span: Range<usize>,
        var_code: u8,
        lvl_code: u8,
        protected: &[Range<usize>],
        out: &mut Vec<TextFix>,
    ) {
        let slice = &full[span.clone()];
        if slice.trim().is_empty() || slice.len() > 3000 {
            return;
        }
        let key = (
            Self::hash_str(slice),
            var_code,
            lvl_code,
            self.options.casual,
        );
        let rel_fixes = if let Some(cached) = self.sentence_cache.get(&key) {
            cached.clone()
        } else {
            let computed = self.analyze_sentence(slice);
            self.sentence_cache.insert(key, computed.clone());
            computed
        };
        for mut f in rel_fixes {
            f.range.start += span.start;
            f.range.end += span.start;
            if self.options.protect_tokens && touches_protected(&f.range, protected) {
                continue;
            }
            if is_variant_pair(&f.original, &f.replacement) {
                continue;
            }
            if self.ignored.contains(&f.original.to_ascii_lowercase()) {
                continue;
            }
            out.push(f);
        }
    }

    fn analyze_sentence<'a>(&self, sentence: &'a str) -> Vec<TextFix> {
        let mut out = Vec::new();
        let mut prev_word: Option<(Range<usize>, &'a str)> = None;
        let mut word_start: Option<usize> = None;
        let english = reads_as_english(sentence, &self.lexicon);

        for (idx, ch) in sentence.char_indices() {
            if ch.is_alphabetic() || ch == '\'' {
                if word_start.is_none() {
                    word_start = Some(idx);
                }
            } else if let Some(ws) = word_start.take() {
                self.check_word(sentence, ws..idx, english, &mut prev_word, &mut out);
            }
        }
        if let Some(ws) = word_start {
            self.check_word(
                sentence,
                ws..sentence.len(),
                english,
                &mut prev_word,
                &mut out,
            );
        }

        let lead = sentence.len() - sentence.trim_start().len();
        let bytes = sentence.as_bytes();
        let mut i = lead;
        while i + 1 < bytes.len() {
            if bytes[i] == b' ' && bytes[i + 1] == b' ' {
                let start = i;
                while i < bytes.len() && bytes[i] == b' ' {
                    i += 1;
                }
                if self.options.level != CheckLevel::Light {
                    out.push(TextFix {
                        range: start..i,
                        original: sentence[start..i].to_owned(),
                        replacement: " ".to_owned(),
                        category: FixCategory::Punctuation,
                        reason: "Extra space",
                    });
                }
            } else {
                i += 1;
            }
        }
        for (idx, ch) in sentence.char_indices() {
            if idx > lead && matches!(ch, ',' | '.' | ';' | '!' | '?') && bytes[idx - 1] == b' ' {
                let (start, end) = (idx - 1, idx + ch.len_utf8());
                out.push(TextFix {
                    range: start..end,
                    original: sentence[start..end].to_owned(),
                    replacement: ch.to_string(),
                    category: FixCategory::Punctuation,
                    reason: "Space before punctuation",
                });
            }
        }
        out
    }

    fn check_word<'a>(
        &self,
        sentence: &'a str,
        range: Range<usize>,
        english: bool,
        prev_word: &mut Option<(Range<usize>, &'a str)>,
        out: &mut Vec<TextFix>,
    ) {
        let word = &sentence[range.clone()];

        if let Some((prev_r, prev_w)) = prev_word.as_ref() {
            let between = &sentence[prev_r.end..range.start];
            if between == " " {
                // 1. Doubled word ("the the") — zero-allocation ASCII comparison
                if prev_w.len() >= 2
                    && prev_w.eq_ignore_ascii_case(word)
                    && ![
                        "had", "that", "is", "very", "really", "so", "no", "bye", "ha",
                    ]
                    .iter()
                    .any(|ok| word.eq_ignore_ascii_case(ok))
                {
                    out.push(TextFix {
                        range: prev_r.start..range.end,
                        original: sentence[prev_r.start..range.end].to_owned(),
                        replacement: (*prev_w).to_owned(),
                        category: FixCategory::Grammar,
                        reason: "Repeated word",
                    });
                    *prev_word = Some((range, word));
                    return;
                }
                // 2. Grammar & agreement checks (Standard / Thorough)
                if english && self.options.level != CheckLevel::Light {
                    if prev_w.eq_ignore_ascii_case("a")
                        && word.len() >= 3
                        && starts_with_vowel_sound(word)
                    {
                        out.push(TextFix {
                            range: prev_r.clone(),
                            original: (*prev_w).to_owned(),
                            replacement: match_case(prev_w, "an"),
                            category: FixCategory::Grammar,
                            reason: "Use 'an' before vowel sound",
                        });
                    } else if prev_w.eq_ignore_ascii_case("they")
                        && word.eq_ignore_ascii_case("was")
                    {
                        out.push(TextFix {
                            range: range.clone(),
                            original: word.to_owned(),
                            replacement: match_case(word, "were"),
                            category: FixCategory::Grammar,
                            reason: "Subject-verb agreement",
                        });
                        *prev_word = Some((range, word));
                        return;
                    }
                }
            }
        }

        // 3. Standalone lowercase "i" -> "I"
        if english && word == "i" && !self.options.casual {
            out.push(TextFix {
                range: range.clone(),
                original: "i".to_owned(),
                replacement: "I".to_owned(),
                category: FixCategory::Grammar,
                reason: "Capitalize pronoun I",
            });
            *prev_word = Some((range, word));
            return;
        }

        // 4. Direct O(1) typo table (zero allocation on lowercase words!)
        let all_lower_ascii = word.bytes().all(|b| b.is_ascii_lowercase() || b == b'\'');
        let lookup_res = if all_lower_ascii {
            self.lexicon.get(word).copied()
        } else {
            let low = word.to_ascii_lowercase();
            self.lexicon.get(low.as_str()).copied()
        };
        // "im" and "dont" are slips in English and ordinary words elsewhere.
        if let Some(target) = lookup_res.filter(|t| english || !t.contains('\'')) {
            let repl = match_case(word, target);
            if repl != word {
                out.push(TextFix {
                    range: range.clone(),
                    original: word.to_owned(),
                    replacement: repl,
                    category: FixCategory::Spelling,
                    reason: "Spelling typo",
                });
            }
            *prev_word = Some((range, word));
            return;
        }

        // 5. The closest common word (lowercase ASCII prose words)
        if english
            && self.options.level != CheckLevel::Light
            && all_lower_ascii
            && let Some(cand) = suggest_fuzzy(word)
        {
            out.push(TextFix {
                range: range.clone(),
                original: word.to_owned(),
                replacement: cand.to_owned(),
                category: FixCategory::Spelling,
                reason: "Dictionary match",
            });
        }

        *prev_word = Some((range, word));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_inflections_are_not_corrected_to_the_base_word() {
        let known = |w: &str| ["sentence", "plan", "carry", "make", "quick"].contains(&w);
        for ok in ["sentences", "planned", "carries", "making", "quickly"] {
            assert!(is_inflection(ok, known), "{ok}");
        }
        assert!(!is_inflection("sentense", known));
        let fixes = AutocorrectPipeline::default().check("It has three sentences.");
        assert!(fixes.is_empty(), "{fixes:?}");
    }

    #[test]
    fn catches_typos_grammar_and_fuzzy_dictionary_while_protecting_code_and_variants() {
        let mut pipe = AutocorrectPipeline::default();
        let text = "I recieve a apple and teh teh colour with informatoin https://teh.dev/recieve `teh` [[teh]].".to_owned();
        let fixes = pipe.check(&text);
        assert!(
            fixes
                .iter()
                .any(|f| f.original == "recieve" && f.replacement == "receive")
        );
        assert!(
            fixes
                .iter()
                .any(|f| f.original == "a" && f.replacement == "an")
        );
        assert!(
            fixes
                .iter()
                .any(|f| f.original == "informatoin" && f.replacement == "information")
        );
        assert!(!fixes.iter().any(|f| f.original.contains("colour")));
        for f in &fixes {
            assert!(!f.original.contains("teh.dev"), "links are left alone");
        }
    }

    fn hints(text: &str) -> Vec<(String, String)> {
        AutocorrectPipeline::default()
            .check(text)
            .into_iter()
            .map(|f| (f.original, f.replacement))
            .collect()
    }

    #[test]
    fn correct_writing_gets_no_hints() {
        for text in [
            "The plant became heavier, and the intercept of the line gives the water potential.",
            "Cylinders of potato tissue were kept in sucrose solutions between 0 and 0.5 mol for an hour.",
            "Turgor falls until the plasma membrane pulls away from the wall, which is called plasmolysis.",
            "Carnot used two isotherms and two adiabats; no reversible cycle rejects less heat.",
            "The eigenvectors of a symmetric matrix are orthogonal, and a unit vector is a useful basis.",
            "A European museum showed a one-page manuscript about a uniform field.",
            "The colour of the centre changed; the color of the center did not.",
            "He had had enough of notetaking, flashcards and microtubules.",
            "Whose turn is it? She's reading the children's books they'd borrowed.",
            "Das Wasser steht im Haus und die Pflanze braucht dringend neue Erde.",
            "Le chat dort dans la maison pendant que nous mangeons du pain.",
        ] {
            assert_eq!(hints(text), [], "{text}");
        }
    }

    #[test]
    fn slips_become_the_word_that_was_meant() {
        for (text, wrong, right) in [
            (
                "The expirement went well today.",
                "expirement",
                "experiment",
            ),
            ("We mesured the mass twice.", "mesured", "measured"),
            ("The temprature was constant.", "temprature", "temperature"),
            (
                "Write it on the balckboard please.",
                "balckboard",
                "blackboard",
            ),
            ("This is an intresting result.", "intresting", "interesting"),
            ("The reasearch is finished now.", "reasearch", "research"),
            ("Dont touch the glass.", "Dont", "Don't"),
            ("It was a interesting day.", "a", "an"),
            ("It was a unimportant day.", "a", "an"),
        ] {
            assert_eq!(
                hints(text),
                [(wrong.to_owned(), right.to_owned())],
                "{text}"
            );
        }
    }

    #[test]
    fn multilingual_proofing_keeps_french_spacing_and_protects_code() {
        let mut pipe = AutocorrectPipeline::default();
        pipe.options = pipe.options.for_document(Some("fr-FR"));
        let text = "Le le chat est dans la maison ! `le le`";
        let fixes = pipe.check(text);
        assert!(
            fixes
                .iter()
                .any(|f| f.original.to_lowercase().contains("le le")),
            "{fixes:?}"
        );
        assert!(!fixes.iter().any(|f| f.original == " !"), "{fixes:?}");
        assert!(fixes.iter().all(|f| f.range.end <= text.find('`').unwrap()));
    }

    #[test]
    fn code_detector_skips_code_blocks() {
        let mut pipe = AutocorrectPipeline::default();
        assert!(
            pipe.check("pub fn main() {\n    let teh = 42;\n    // recieve\n}\n")
                .is_empty()
        );
    }
}
