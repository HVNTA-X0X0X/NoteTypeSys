//! What kind of word a word can be. English and German have word classes, the other languages do not.

use crate::Lang;
use std::collections::HashMap;

/// Word classes of English.
pub mod en {
    pub const NSG: u32 = 1;
    pub const NPL: u32 = 1 << 1;
    pub const MASS: u32 = 1 << 2;
    pub const VB: u32 = 1 << 3;
    pub const VBZ: u32 = 1 << 4;
    pub const VBD: u32 = 1 << 5;
    pub const VBN: u32 = 1 << 6;
    pub const VBG: u32 = 1 << 7;
    pub const JJ: u32 = 1 << 8;
    pub const RB: u32 = 1 << 9;
    pub const PREP: u32 = 1 << 10;
    pub const DET: u32 = 1 << 11;
    pub const PRON: u32 = 1 << 12;
    pub const CONJ: u32 = 1 << 13;
    pub const JJR: u32 = 1 << 14;
    pub const JJS: u32 = 1 << 15;
}

/// Word classes of German.
pub mod de {
    /// Singular of a masculine, feminine or neuter noun.
    pub const M: u32 = 1;
    pub const F: u32 = 1 << 1;
    pub const N: u32 = 1 << 2;
    pub const PL: u32 = 1 << 3;
    /// The genitive, "Hundes".
    pub const GEN: u32 = 1 << 4;
    /// Stands without an article too: "Musik".
    pub const MASSE: u32 = 1 << 5;
    /// Counted without a plural: "drei Uhr".
    pub const UNIT: u32 = 1 << 6;
    pub const INF: u32 = 1 << 7;
    pub const V1: u32 = 1 << 8;
    pub const V2: u32 = 1 << 9;
    pub const V3: u32 = 1 << 10;
    pub const V2P: u32 = 1 << 11;
    pub const PART: u32 = 1 << 12;
    /// The past of the first and third person.
    pub const PAST: u32 = 1 << 13;
    pub const PASTPL: u32 = 1 << 14;
    pub const ADJ: u32 = 1 << 15;
    /// Known, but its gender depends on the meaning.
    pub const EITHER: u32 = 1 << 16;
    pub const NOUN: u32 = M | F | N | PL | GEN | EITHER | UNIT;
    pub const VERB: u32 = INF | V1 | V2 | V3 | V2P | PAST | PASTPL;
}

/// The names that the rule files use.
pub fn class_of(name: &str) -> Option<u32> {
    use crate::token::class;
    Some(match name {
        "NSG" => en::NSG,
        "NPL" => en::NPL,
        "MASS" => en::MASS,
        "VB" => en::VB,
        "VBZ" => en::VBZ,
        "VBD" => en::VBD,
        "VBN" => en::VBN,
        "VBG" => en::VBG,
        "JJ" => en::JJ,
        "RB" => en::RB,
        "PREP" => en::PREP,
        "DET" => en::DET,
        "PRON" => en::PRON,
        "CONJ" => en::CONJ,
        "JJR" => en::JJR,
        "JJS" => en::JJS,
        "M" => de::M,
        "F" => de::F,
        "N" => de::N,
        "PL" => de::PL,
        "GEN" => de::GEN,
        "MASSE" => de::MASSE,
        "UNIT" => de::UNIT,
        "INF" => de::INF,
        "V1" => de::V1,
        "V2" => de::V2,
        "V3" => de::V3,
        "V2P" => de::V2P,
        "PART" => de::PART,
        "PAST" => de::PAST,
        "PASTPL" => de::PASTPL,
        "ADJ" => de::ADJ,
        "NOUN" => de::NOUN,
        "VERB" => de::VERB,
        "num" => class::NUM,
        "punct" => class::PUNCT,
        "word" => class::WORD,
        "cap" => class::CAP,
        "low" => class::LOW,
        "tight" => class::TIGHT,
        _ => return None,
    })
}

/// A form of a word that a replacement asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Base,
    Third,
    Past,
    Participle,
    Plural,
    Singular,
    Upper,
    Lower,
    AllUpper,
    AllLower,
}

impl Form {
    pub const NAMES: &'static [(&'static str, Form)] = &[
        (".base", Form::Base),
        (".vbz", Form::Third),
        (".past", Form::Past),
        (".part", Form::Participle),
        (".pl", Form::Plural),
        (".sg", Form::Singular),
        (".up", Form::Upper),
        (".low", Form::Lower),
    ];
}

pub fn upper_first(s: &str) -> String {
    let mut it = s.chars();
    it.next()
        .map_or(String::new(), |c| c.to_uppercase().chain(it).collect())
}

fn lower_first(s: &str) -> String {
    let mut it = s.chars();
    it.next()
        .map_or(String::new(), |c| c.to_lowercase().chain(it).collect())
}

pub enum Lexicon {
    None,
    En(English),
    De(German),
}

impl Lexicon {
    pub fn of(lang: Lang) -> Self {
        match lang {
            Lang::En => Self::En(English::new()),
            Lang::De => Self::De(German::new()),
            _ => Self::None,
        }
    }

    pub fn tags(&self, low: &str) -> u32 {
        match self {
            Self::None => 0,
            Self::En(e) => e.tags(low),
            Self::De(d) => d.tags(low),
        }
    }

    pub fn inflect(&self, word: &str, form: Form) -> Option<String> {
        match form {
            Form::Upper => Some(upper_first(word)),
            Form::Lower => Some(lower_first(word)),
            Form::AllUpper => Some(word.to_uppercase()),
            Form::AllLower => Some(word.to_lowercase()),
            _ => match self {
                Self::En(e) => e.inflect(&word.to_lowercase(), form),
                _ => None,
            },
        }
    }
}

// ---- English ----

/// 65,536 buckets by hash, their sizes, and for each word 16 bits of the hash and the number of its
/// set of classes. The table is read as it lies in the program, without a copy. It does not hold the
/// words: one unknown word in about 100,000 is taken for a known one.
static TABLE: &[u8] = include_bytes!("../data/harper/en.lex");
static IRREGULAR: &str = include_str!("../data/harper/en_irregular.txt");

const BUCKETS: usize = 1 << 16;

fn hash(word: &str) -> u32 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in word.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    (h ^ (h >> 32)) as u32
}

/// Writes the table that [`English`] reads.
pub fn pack_table(words: &std::collections::BTreeMap<String, u32>) -> Vec<u8> {
    let mut sets: Vec<u32> = words.values().copied().collect();
    sets.sort_unstable();
    sets.dedup();
    assert!(sets.len() <= 255);
    let mut buckets = vec![Vec::new(); BUCKETS];
    for (w, t) in words {
        let h = hash(w);
        let set = sets.binary_search(t).unwrap() as u8;
        buckets[(h >> 16) as usize].push((h as u16, set));
    }
    let mut out = vec![sets.len() as u8];
    out.extend(sets.iter().flat_map(|s| s.to_le_bytes()));
    out.extend(buckets.iter().map(|b| u8::try_from(b.len()).unwrap()));
    let mut at = 0u32;
    for (i, b) in buckets.iter().enumerate() {
        if i % 64 == 0 {
            out.extend(at.to_le_bytes());
        }
        at += b.len() as u32;
    }
    for (h, set) in buckets.into_iter().flatten() {
        out.extend(h.to_le_bytes());
        out.push(set);
    }
    out
}

pub struct English {
    /// base -> past, participle
    verbs: HashMap<&'static str, (&'static str, &'static str)>,
    verb_of: HashMap<&'static str, &'static str>,
    plurals: HashMap<&'static str, &'static str>,
    singulars: HashMap<&'static str, &'static str>,
}

impl English {
    fn new() -> Self {
        let mut e = Self {
            verbs: HashMap::new(),
            verb_of: HashMap::new(),
            plurals: HashMap::new(),
            singulars: HashMap::new(),
        };
        for line in IRREGULAR.lines() {
            let w: Vec<&str> = line.split(' ').collect();
            match w[..] {
                ["v", base, past, part] => {
                    e.verbs.insert(base, (past, part));
                    e.verb_of.entry(past).or_insert(base);
                    e.verb_of.entry(part).or_insert(base);
                }
                ["n", one, many] => {
                    e.plurals.insert(one, many);
                    e.singulars.insert(many, one);
                }
                _ => {}
            }
        }
        for (form, base) in [
            ("has", "have"),
            ("is", "be"),
            ("are", "be"),
            ("am", "be"),
            ("was", "be"),
            ("were", "be"),
        ] {
            e.verb_of.insert(form, base);
        }
        e
    }

    fn tags(&self, low: &str) -> u32 {
        let Some(&sets) = TABLE.first() else { return 0 };
        let sizes = 1 + sets as usize * 4;
        let starts = sizes + BUCKETS;
        let entries = starts + BUCKETS / 64 * 4;
        let h = hash(low);
        let bucket = (h >> 16) as usize;
        let four = |at: usize| u32::from_le_bytes(TABLE[at..at + 4].try_into().unwrap());
        let group = bucket / 64;
        let before: usize = TABLE[sizes + group * 64..sizes + bucket]
            .iter()
            .map(|&n| n as usize)
            .sum();
        let first = entries + (four(starts + group * 4) as usize + before) * 3;
        let list = &TABLE[first..first + TABLE[sizes + bucket] as usize * 3];
        list.as_chunks::<3>()
            .0
            .iter()
            .find(|e| e[..2] == (h as u16).to_le_bytes())
            .map_or(0, |e| four(1 + e[2] as usize * 4))
    }

    fn is(&self, word: &str, class: u32) -> bool {
        self.tags(word) & class != 0
    }

    fn base(&self, w: &str) -> Option<String> {
        if let Some(b) = self.verb_of.get(w) {
            return Some(b.to_string());
        }
        let cut = |n: usize| w.get(..w.len().checked_sub(n)?).map(str::to_owned);
        let mut maybe = Vec::new();
        if w.ends_with("ies") || w.ends_with("ied") {
            maybe.push(cut(3).map(|s| s + "y"));
        }
        if w.ends_with("ing") {
            maybe.extend([cut(3).map(|s| s + "e"), cut(3), cut(4)]);
        } else if w.ends_with("ed") {
            maybe.extend([cut(1), cut(2), cut(3)]);
        } else if w.ends_with('s') {
            maybe.extend([cut(1), cut(2)]);
        }
        maybe
            .into_iter()
            .flatten()
            .find(|m| self.is(m, en::VB))
            .or_else(|| self.is(w, en::VB).then(|| w.to_owned()))
    }

    fn inflect(&self, low: &str, form: Form) -> Option<String> {
        let with_s = |b: &str| {
            let vowel = |i: usize| b.as_bytes().get(i).is_some_and(|c| b"aeou".contains(c));
            if b.ends_with('y') && !vowel(b.len().wrapping_sub(2)) {
                format!("{}ies", &b[..b.len() - 1])
            } else if ["s", "x", "z", "ch", "sh"].iter().any(|e| b.ends_with(e)) {
                format!("{b}es")
            } else {
                format!("{b}s")
            }
        };
        match form {
            Form::Base => self.base(low),
            Form::Third => {
                let b = self.base(low)?;
                Some(match b.as_str() {
                    "have" => "has".into(),
                    "be" => "is".into(),
                    "do" => "does".into(),
                    "go" => "goes".into(),
                    b => with_s(b),
                })
            }
            Form::Past | Form::Participle => {
                let b = self.base(low)?;
                if let Some((past, part)) = self.verbs.get(b.as_str()) {
                    return Some(if form == Form::Past { past } else { part }.to_string());
                }
                if b == "be" {
                    return Some(if form == Form::Past { "was" } else { "been" }.into());
                }
                let last = b.chars().last()?;
                [
                    format!("{b}d"),
                    format!("{}ied", &b[..b.len() - 1]),
                    format!("{b}ed"),
                    format!("{b}{last}ed"),
                ]
                .into_iter()
                .find(|f| self.is(f, en::VBD | en::VBN))
            }
            Form::Plural => {
                let p = self
                    .plurals
                    .get(low)
                    .map_or_else(|| with_s(low), |p| p.to_string());
                self.is(&p, en::NPL).then_some(p)
            }
            Form::Singular => {
                if let Some(s) = self.singulars.get(low) {
                    return Some(s.to_string());
                }
                let cut = |n: usize| low.get(..low.len().checked_sub(n)?).map(str::to_owned);
                [
                    cut(3).filter(|_| low.ends_with("ies")).map(|s| s + "y"),
                    cut(1),
                    cut(2),
                ]
                .into_iter()
                .flatten()
                .find(|s| self.is(s, en::NSG))
            }
            _ => None,
        }
    }
}

// ---- German ----

static WORDS: &str = include_str!("../data/own/de_words.txt");

/// The forms of a verb: infinitive, ich, du, er, ihr, participle, past.
pub type Verb = [String; 7];

pub struct German {
    words: HashMap<Box<str>, u32>,
    verbs: Vec<Verb>,
    verb_of: HashMap<Box<str>, u16>,
}

fn umlaut(s: &str) -> String {
    let Some(at) = s.rfind(['a', 'o', 'u']) else {
        return s.to_owned();
    };
    let at = if s[..at].ends_with('a') { at - 1 } else { at };
    let to = match &s[at..=at] {
        "a" => "ä",
        "o" => "ö",
        _ => "ü",
    };
    format!("{}{to}{}", &s[..at], &s[at + 1..])
}

/// The dictionary writes ß as ss, so that German and Swiss spelling are the same to it.
fn fold(low: &str) -> std::borrow::Cow<'_, str> {
    if low.contains('ß') {
        low.replace('ß', "ss").into()
    } else {
        low.into()
    }
}

impl German {
    fn new() -> Self {
        let mut g = Self {
            words: HashMap::new(),
            verbs: Vec::new(),
            verb_of: HashMap::new(),
        };
        for line in WORDS.lines() {
            let mut it = line.split_whitespace();
            match it.next() {
                Some(gender @ ("m" | "f" | "n")) => {
                    let how = it.next().unwrap_or("");
                    let class = match gender {
                        "m" => de::M,
                        "f" => de::F,
                        _ => de::N,
                    };
                    for w in it {
                        g.noun(w, class, how);
                    }
                }
                Some("x") => it.for_each(|w| {
                    g.words.insert(w.into(), de::EITHER);
                }),
                Some("unit") => it.for_each(|w| g.put(w, de::UNIT)),
                Some("v") => {
                    let rest: Vec<&str> = it.collect();
                    if rest[0] == "weak" {
                        rest[1..].iter().for_each(|w| g.weak(w));
                    } else {
                        g.verb(std::array::from_fn(|i| rest[i].to_owned()));
                    }
                }
                Some("a") => it.for_each(|w| g.put(w, de::ADJ)),
                _ => {}
            }
        }
        g
    }

    fn put(&mut self, word: &str, class: u32) {
        *self.words.entry(word.into()).or_default() |= class;
    }

    fn noun(&mut self, w: &str, class: u32, how: &str) {
        self.put(w, class | if how == "0" { de::MASSE } else { 0 });
        if class != de::F {
            self.put(&format!("{w}s"), de::GEN);
            self.put(&format!("{w}es"), de::GEN);
        }
        if how == "0" {
            return;
        }
        let (stem, end) = match how.strip_prefix('"') {
            Some(end) => (umlaut(w), end),
            None => (w.to_owned(), how),
        };
        let short = || w.strip_suffix("um").or(w.strip_suffix("on"));
        let many = match end {
            "-" => stem,
            "um" | "ien" if short().is_some() => format!("{}en", short().unwrap()),
            end => format!("{stem}{end}"),
        };
        // "den Studenten" is one or many.
        let weak = class == de::M && matches!(how, "en" | "n");
        self.put(&many, de::PL | if weak { de::M } else { 0 });
        if !many.ends_with(['n', 's']) {
            self.put(&format!("{many}n"), de::PL);
        }
    }

    fn weak(&mut self, inf: &str) {
        let n = if inf.ends_with("en") { 2 } else { 1 };
        let stem = &inf[..inf.len() - n];
        let needs_e = stem.ends_with(['t', 'd'])
            || ["chn", "ffn", "gn", "tm"].iter().any(|e| stem.ends_with(e));
        let e = if needs_e { "e" } else { "" };
        let du = if stem.ends_with(['s', 'z']) {
            "t".into()
        } else {
            format!("{e}st")
        };
        let t = format!("{stem}{e}t");
        let ge = !["be", "er", "ver", "ent", "zer", "ge", "über", "unter"]
            .iter()
            .any(|p| {
                inf.strip_prefix(p).is_some_and(|r| r.len() > 4)
                    && !matches!(inf, "beten" | "erben")
            })
            && !inf.ends_with("ieren");
        let ich = match stem.strip_suffix("el") {
            Some(s) if n == 1 => format!("{s}le"),
            _ => format!("{stem}e"),
        };
        self.verb([
            inf.into(),
            ich,
            format!("{stem}{du}"),
            t.clone(),
            t.clone(),
            if ge { format!("ge{t}") } else { t.clone() },
            format!("{t}e"),
        ]);
    }

    fn verb(&mut self, forms: Verb) {
        let n = self.verbs.len() as u16;
        let classes = [de::INF, de::V1, de::V2, de::V3, de::V2P, de::PART, de::PAST];
        for (f, class) in forms.iter().zip(classes) {
            self.put(f, class);
            self.verb_of.entry(f.as_str().into()).or_insert(n);
        }
        let past = &forms[6];
        let many = if past.ends_with('e') {
            format!("{past}n")
        } else {
            format!("{past}en")
        };
        for (f, class) in [
            (many, de::PASTPL),
            (format!("{past}st"), de::V2),
            (format!("{past}t"), de::V2P),
        ] {
            self.put(&f, class);
            self.verb_of.entry(f.into()).or_insert(n);
        }
        self.verbs.push(forms);
    }

    /// The verb that a form belongs to.
    pub fn verb_of(&self, low: &str) -> Option<&Verb> {
        self.verb_of
            .get(&*fold(low))
            .map(|&n| &self.verbs[n as usize])
    }

    fn tags(&self, low: &str) -> u32 {
        let low = &*fold(low);
        if let Some(&t) = self.words.get(low) {
            return t | self.adjective(low);
        }
        // Of "Mathe-Lehrer" and "Apfelkuchen", the last part decides.
        let last = low.rsplit('-').next().unwrap_or(low);
        if last.len() < low.len() {
            return self.tags(last) & de::NOUN;
        }
        let adjective = self.adjective(low);
        if adjective != 0 {
            return adjective;
        }
        for (i, _) in low.char_indices().skip(3) {
            let rest = &low[i..];
            if rest.chars().count() < 4 {
                break;
            }
            if let Some(t) = self.words.get(rest).filter(|t| **t & de::NOUN != 0) {
                return t & (de::NOUN | de::MASSE);
            }
        }
        for (end, class) in [
            ("ungen", de::PL),
            ("heiten", de::PL),
            ("keiten", de::PL),
            ("schaften", de::PL),
            ("ionen", de::PL),
            ("täten", de::PL),
            ("erinnen", de::PL),
            ("ung", de::F),
            ("heit", de::F),
            ("keit", de::F),
            ("schaft", de::F),
            ("tion", de::F),
            ("sion", de::F),
            ("tät", de::F),
            ("erin", de::F),
            ("ismus", de::M | de::MASSE),
        ] {
            if low.strip_suffix(end).is_some_and(|r| r.len() >= 3) {
                return class;
            }
        }
        0
    }

    /// Whether this is an adjective with an ending, "schönen", or without one.
    fn adjective(&self, low: &str) -> u32 {
        let known = |s: &str| {
            self.words.get(s).is_some_and(|t| t & de::ADJ != 0)
                || s.len() > 5
                    && ["ig", "lich", "isch", "bar", "sam", "los", "haft", "voll"]
                        .iter()
                        .any(|e| s.ends_with(e))
        };
        let stem = ["en", "er", "es", "em", "e"]
            .iter()
            .filter_map(|e| low.strip_suffix(e))
            .any(known);
        if stem || self.words.get(low).is_some_and(|t| t & de::ADJ != 0) {
            de::ADJ
        } else {
            0
        }
    }

    pub fn is_adjective_stem(&self, s: &str) -> bool {
        self.adjective(s) != 0 || self.adjective(&format!("{s}e")) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_words_have_classes_and_forms() {
        let l = Lexicon::of(Lang::En);
        assert_eq!(l.tags("books") & (en::NPL | en::NSG), en::NPL);
        assert!(l.tags("went") & en::VBD != 0 && l.tags("went") & en::VB == 0);
        assert_eq!(l.tags("qwrtzp"), 0);
        for (w, f, to) in [
            ("went", Form::Base, "go"),
            ("goes", Form::Participle, "gone"),
            ("stopped", Form::Base, "stop"),
            ("use", Form::Past, "used"),
            ("try", Form::Third, "tries"),
            ("play", Form::Third, "plays"),
            ("make", Form::Past, "made"),
            ("child", Form::Plural, "children"),
            ("cities", Form::Singular, "city"),
            ("box", Form::Plural, "boxes"),
        ] {
            assert_eq!(l.inflect(w, f).as_deref(), Some(to), "{w} {f:?}");
        }
    }

    #[test]
    fn german_words_have_classes() {
        let l = Lexicon::of(Lang::De);
        let is =
            |w: &str, t: u32| assert_eq!(l.tags(w) & (de::M | de::F | de::N | de::PL), t, "{w}");
        is("haus", de::N);
        is("häuser", de::PL);
        is("strasse", de::F);
        is("straße", de::F);
        is("apfelkuchen", de::M | de::PL);
        is("studenten", de::M | de::PL);
        is("museen", de::PL);
        is("bundesregierung", de::F);
        is("mathe-lehrer", de::M | de::PL);
        is("gegenteil", 0);
        assert!(
            l.tags("schönen") & de::ADJ != 0
                && l.tags("gehst") & de::V2 != 0
                && l.tags("gemacht") & de::PART != 0
        );
        assert!(l.tags("arbeitest") & de::V2 != 0 && l.tags("öffnet") & de::V3 != 0);
    }
}
