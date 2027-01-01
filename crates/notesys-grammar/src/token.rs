//! Words, numbers and marks of a paragraph, and where its sentences end.

use crate::Lang;

/// What a token is. The lower 20 bits hold the word classes of the language, see [`crate::lexicon`].
pub mod class {
    pub const NUM: u32 = 1 << 20;
    pub const PUNCT: u32 = 1 << 21;
    pub const WORD: u32 = 1 << 22;
    pub const CAP: u32 = 1 << 23;
    pub const LOW: u32 = 1 << 24;
    /// Code, formulas, addresses and file names. No rule reads them.
    pub const OPAQUE: u32 = 1 << 25;
    /// Capitals inside, as in `PDF` or `McDonald`.
    pub const ODD: u32 = 1 << 26;
    /// No space stands before it.
    pub const TIGHT: u32 = 1 << 27;
}
use class::*;

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    /// Where the lowercase form lies in [`Tokens::low`].
    low: (u32, u32),
    pub tags: u32,
    /// The number of the word among the words the rules name, 0 for any other.
    pub id: u32,
}

impl Token {
    pub fn is(&self, class: u32) -> bool {
        self.tags & class != 0
    }

    pub fn range(&self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }
}

#[derive(Default)]
pub struct Tokens {
    pub list: Vec<Token>,
    low: String,
    /// Token ranges, one for each sentence.
    pub sentences: Vec<(u32, u32)>,
}

impl Tokens {
    pub fn low(&self, t: &Token) -> &str {
        &self.low[t.low.0 as usize..t.low.1 as usize]
    }

    /// Reads one paragraph. The buffers are kept from call to call.
    pub fn read(&mut self, text: &str, lang: Lang) {
        self.list.clear();
        self.low.clear();
        self.sentences.clear();
        let mut at = 0;
        let mut tight = false;
        while let Some(c) = text[at..].chars().next() {
            if c.is_whitespace() || matches!(c, '\u{200b}' | '\u{feff}') {
                at += c.len_utf8();
                tight = false;
                continue;
            }
            let end;
            if let Some(len) = opaque(&text[at..], tight) {
                end = at + len;
                self.push(text, at, end, OPAQUE, tight, lang);
            } else if is_unspaced(c) {
                end = at + c.len_utf8();
                self.push(text, at, end, WORD | LOW, tight, lang);
            } else if c.is_alphanumeric() || starts_with_apostrophe(&text[at..], lang) {
                end = word_end(text, at);
                self.word(text, at, end, tight, lang);
            } else {
                end = at + c.len_utf8();
                self.push(text, at, end, PUNCT, tight, lang);
            }
            at = end;
            tight = true;
        }
        self.split(text);
    }

    /// Takes a word apart where its language writes two words as one: "do|n't", "l'|homme".
    fn word(&mut self, text: &str, start: usize, end: usize, tight: bool, lang: Lang) {
        let word = &text[start..end];
        let mut cut = Vec::new();
        if word.contains(['\'', '\u{2019}']) {
            match lang {
                Lang::En => {
                    let low = word.to_lowercase().replace('\u{2019}', "'");
                    let tail = ["n't", "'s", "'re", "'ve", "'ll", "'d", "'m"]
                        .iter()
                        .find(|t| low.len() > t.len() && low.ends_with(**t));
                    if let Some(tail) = tail {
                        // Counted from the end in characters, since ’ is longer than '.
                        let back = word.char_indices().rev().nth(tail.len() - 1);
                        cut.extend(back.map(|(i, _)| i));
                    }
                }
                Lang::Fr | Lang::It => {
                    cut.extend(
                        word.match_indices(['\'', '\u{2019}'])
                            .map(|(i, a)| i + a.len()),
                    );
                }
                Lang::Nl | Lang::Af | Lang::Tr => {}
                _ => cut.extend(
                    word.match_indices(['\'', '\u{2019}'])
                        .flat_map(|(i, a)| [i, i + a.len()]),
                ),
            }
        }
        let mut from = 0;
        let mut tight = tight;
        for to in cut.into_iter().chain([word.len()]) {
            if to > from {
                let class = word_class(&word[from..to]);
                self.push(text, start + from, start + to, class, tight, lang);
                (from, tight) = (to, true);
            }
        }
    }

    fn push(&mut self, text: &str, start: usize, end: usize, class: u32, tight: bool, lang: Lang) {
        let from = self.low.len() as u32;
        if class & OPAQUE == 0 {
            for c in text[start..end].chars() {
                match c {
                    '\u{2019}' => self.low.push('\''),
                    '\u{2010}' | '\u{2011}' => self.low.push('-'),
                    '\u{ad}' => {}
                    'I' if lang == Lang::Tr => self.low.push('ı'),
                    'İ' if lang == Lang::Tr => self.low.push('i'),
                    c if c.is_ascii() => self.low.push(c.to_ascii_lowercase()),
                    c => self.low.extend(c.to_lowercase()),
                }
            }
        }
        self.list.push(Token {
            start: start as u32,
            end: end as u32,
            low: (from, self.low.len() as u32),
            tags: class | if tight { TIGHT } else { 0 },
            id: 0,
        });
    }

    fn split(&mut self, text: &str) {
        let mut from = 0;
        for i in 0..self.list.len() {
            if self.ends_sentence(text, i) {
                self.sentences.push((from as u32, i as u32 + 1));
                from = i + 1;
            }
        }
        if from < self.list.len() {
            self.sentences.push((from as u32, self.list.len() as u32));
        }
    }

    fn ends_sentence(&self, text: &str, i: usize) -> bool {
        let slice = |t: &Token| &text[t.range()];
        let t = &self.list[i];
        if !t.is(PUNCT) {
            return false;
        }
        let closes = |s: &str| {
            matches!(
                s,
                "\"" | "\u{201c}"
                    | "\u{201d}"
                    | "\u{bb}"
                    | "\u{ab}"
                    | ")"
                    | "\u{2019}"
                    | "'"
                    | "」"
                    | "』"
                    | "）"
            )
        };
        let ends = |s: &str| {
            matches!(
                s,
                "." | "!" | "?" | "\u{2026}" | "。" | "！" | "？" | "।" | "؟" | "۔"
            )
        };
        let mark = slice(t);
        let next = self.list.get(i + 1);
        // The mark before a closing quote does not end the sentence, the quote does.
        if ends(mark) {
            if next.is_some_and(|n| n.is(TIGHT) && (closes(slice(n)) || ends(slice(n)))) {
                return false;
            }
        } else if !(closes(mark) && t.is(TIGHT) && i > 0 && ends(slice(&self.list[i - 1]))) {
            return false;
        }
        let Some(next) = next else { return true };
        if mark.len() > 1 && !closes(mark) && mark != "\u{2026}" {
            return true;
        }
        if next.is(TIGHT) {
            return false;
        }
        if mark == "." && i > 0 {
            let before = &self.list[i - 1];
            if before.is(OPAQUE) {
                return true;
            }
            if before.is(NUM) {
                // "3. Mai", "am 14. und 15."
                return before.end - before.start > 2 && !next.is(LOW);
            }
            if before.is(WORD) && is_abbreviation(self.low(before)) {
                return false;
            }
        }
        true
    }
}

/// Characters of scripts that put no spaces between words. Each is a token of its own.
pub fn is_unspaced(c: char) -> bool {
    matches!(c, '\u{3005}'..='\u{3007}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

/// Letters that ride on others: accents, the virama and nukta of Indic scripts, joiners.
pub fn rides(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{5b0}'..='\u{5c7}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}'
        | '\u{6d6}'..='\u{6ed}' | '\u{900}'..='\u{903}' | '\u{93a}'..='\u{94f}' | '\u{951}'..='\u{957}' | '\u{962}' | '\u{963}'
        | '\u{a01}'..='\u{a03}' | '\u{a3c}'..='\u{a51}' | '\u{a70}'..='\u{a75}' | '\u{b82}' | '\u{bbe}'..='\u{bcd}'
        | '\u{c00}'..='\u{c04}' | '\u{c3c}'..='\u{c56}' | '\u{200c}' | '\u{200d}')
}

fn word_class(word: &str) -> u32 {
    let Some(first) = word.chars().find(|c| c.is_alphanumeric()) else {
        return PUNCT;
    };
    if first.is_numeric() {
        return NUM;
    }
    let odd = word
        .split('-')
        .any(|part| part.chars().skip(1).any(char::is_uppercase));
    WORD | if first.is_uppercase() { CAP } else { LOW } | if odd { ODD } else { 0 }
}

/// The article 'n of Afrikaans and 't of Dutch.
fn starts_with_apostrophe(s: &str, lang: Lang) -> bool {
    let mut it = s.chars();
    matches!(lang, Lang::Af | Lang::Nl)
        && matches!(it.next(), Some('\'' | '\u{2019}'))
        && it.next().is_some_and(char::is_alphabetic)
        && !it.next().is_some_and(char::is_alphabetic)
}

fn word_end(text: &str, from: usize) -> usize {
    let mut end = from;
    let mut it = text[from..].char_indices().peekable();
    let number = text[from..].chars().next().is_some_and(char::is_numeric);
    while let Some((i, c)) = it.next() {
        if i > 0 && is_unspaced(c) {
            break;
        }
        let next = it.peek().map(|n| n.1);
        let inner = if number {
            matches!(c, '.' | ',' | '\'' | '\u{2019}' | ':') && next.is_some_and(char::is_numeric)
        } else {
            matches!(
                c,
                '\'' | '\u{2019}' | '-' | '\u{ad}' | '\u{2010}' | '\u{2011}'
            ) && next.is_some_and(char::is_alphanumeric)
        };
        if c.is_alphanumeric() || rides(c) || inner || i == 0 {
            end = from + i + c.len_utf8();
        } else {
            break;
        }
    }
    end
}

/// The length of code, a formula, an address or a file name at the start of `s`.
fn opaque(s: &str, tight: bool) -> Option<usize> {
    let first = s.as_bytes()[0];
    // Looked for nearby only, so that odd marks cost nothing.
    let closed = |mark: &str, close: &str| {
        let rest = s.strip_prefix(mark)?;
        let mut near = rest.len().min(400);
        while !rest.is_char_boundary(near) {
            near -= 1;
        }
        let len = rest[..near].find(close)?;
        (len > 0).then_some(mark.len() + len + close.len())
    };
    match first {
        b'`' => return closed("`", "`"),
        // "$5 and $6" is money.
        b'$' => {
            return closed("$", "$").filter(|n| {
                let inside = &s[1..*n - 1];
                inside.trim() == inside && !inside.starts_with(|c: char| c.is_ascii_digit())
            });
        }
        b'[' if s.starts_with("[[") => return closed("[[", "]]"),
        _ if tight
            || !(first.is_ascii_alphanumeric()
                || matches!(first, b'/' | b'~' | b'.' | b'\\' | b'#' | b'@')) =>
        {
            return None;
        }
        _ => {}
    }
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    let chunk = s[..end].trim_end_matches([
        '.', ',', ';', ':', '!', '?', ')', '"', '\'', '\u{2019}', '\u{201c}', '\u{201d}', '\u{bb}',
    ]);
    let b = chunk.as_bytes();
    let special = match first {
        b'\\' | b'#' | b'@' => b.len() > 1 && b[1].is_ascii_alphanumeric(),
        _ => {
            chunk.contains("://")
                || chunk.starts_with("www.")
                || b.iter().any(|b| matches!(b, b'_' | b'@' | b'\\' | b'='))
                || chunk.contains("()")
                || chunk.contains("::")
                || (matches!(first, b'/' | b'~') && b.len() > 1)
                // "file.txt", "Name.docx", "example.org", but not "Ende.dann" or "z.B.".
                || chunk.rsplit_once('.').is_some_and(|(stem, ext)| {
                    stem.len() > 1 && !stem.ends_with('.') && is_extension(ext.split('/').next().unwrap_or(ext))
                })
        }
    };
    special.then_some(chunk.len())
}

fn is_extension(s: &str) -> bool {
    matches!(
        s,
        "txt"
            | "md"
            | "pdf"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
            | "csv"
            | "json"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "ts"
            | "py"
            | "rs"
            | "c"
            | "h"
            | "cpp"
            | "java"
            | "exe"
            | "dll"
            | "zip"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "svg"
            | "mp3"
            | "mp4"
            | "wav"
            | "toml"
            | "yaml"
            | "yml"
            | "ini"
            | "log"
            | "com"
            | "org"
            | "net"
            | "ch"
            | "de"
            | "io"
            | "edu"
            | "gov"
            | "uk"
            | "fr"
            | "eu"
            | "app"
            | "dev"
            | "info"
    )
}

/// Short forms that end in a full stop without ending the sentence.
fn is_abbreviation(low: &str) -> bool {
    low.chars().count() == 1
        || matches!(
            low,
            "dr" | "mr"
                | "mrs"
                | "ms"
                | "prof"
                | "st"
                | "sr"
                | "jr"
                | "vs"
                | "eg"
                | "ie"
                | "fig"
                | "vol"
                | "pp"
                | "approx"
                | "dept"
                | "est"
                | "inc"
                | "ltd"
                | "corp"
                | "gen"
                | "col"
                | "sgt"
                | "bzw"
                | "ca"
                | "vgl"
                | "nr"
                | "abb"
                | "abs"
                | "art"
                | "bspw"
                | "evtl"
                | "ggf"
                | "inkl"
                | "exkl"
                | "max"
                | "min"
                | "sog"
                | "str"
                | "tel"
                | "zb"
                | "dh"
                | "ua"
                | "jh"
                | "jhd"
                | "chr"
                | "hrsg"
                | "bd"
                | "kap"
                | "aufl"
                | "allg"
                | "gest"
                | "geb"
                | "engl"
                | "lat"
                | "franz"
                | "dt"
                | "mio"
                | "mrd"
                | "std"
                | "sek"
                | "resp"
                | "frz"
                | "griech"
                | "ital"
                | "zit"
                | "phil"
                | "med"
                | "rer"
                | "nat"
                | "ff"
                | "jan"
                | "feb"
                | "apr"
                | "aug"
                | "sept"
                | "sep"
                | "okt"
                | "oct"
                | "nov"
                | "dez"
                | "dec"
                | "al"
                | "ing"
                | "dipl"
                | "lic"
                | "bes"
                | "insb"
                | "urspr"
                | "mme"
                | "mlle"
                | "sra"
                | "srta"
                | "ud"
                | "uds"
                | "pág"
                | "núm"
                | "ex"
                | "sig"
                | "dott"
                | "avv"
                | "ecc"
                | "dhr"
                | "mevr"
                | "mw"
                | "bijv"
                | "nl"
                | "ul"
                | "np"
                | "tzn"
                | "tzw"
                | "tj"
                | "им"
                | "гг"
                | "др"
                | "пр"
                | "стр"
                | "рис"
                | "руб"
                | "тыс"
                | "млн"
                | "млрд"
                | "ул"
                | "bv"
                | "mnr"
                | "vb"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(text: &str, lang: Lang) -> Vec<Vec<&str>> {
        let mut t = Tokens::default();
        t.read(text, lang);
        t.sentences
            .iter()
            .map(|&(a, b)| {
                t.list[a as usize..b as usize]
                    .iter()
                    .map(|t| &text[t.range()])
                    .collect()
            })
            .collect()
    }

    #[test]
    fn sentences_end_where_they_should() {
        let count = |s, l| parts(s, l).len();
        assert_eq!(
            count("Dr. Meier kam am 3. Mai. Er ging z.B. nach Bern.", Lang::De),
            2
        );
        assert_eq!(count("\"Stop!\" he said. Then he left.", Lang::En), 3);
        assert_eq!(count("It costs 3.50 francs. Fine.", Lang::En), 2);
        assert_eq!(count("我来了。你好吗？", Lang::Zh), 2);
        assert_eq!(count("यह घर है। वह पेड़ है।", Lang::Hi), 2);
        assert_eq!(count("", Lang::En), 0);
    }

    #[test]
    fn words_follow_their_language() {
        assert_eq!(parts("don't it’s", Lang::En), [["do", "n't", "it", "’s"]]);
        assert_eq!(
            parts("l'homme qu’il", Lang::Fr),
            [["l'", "homme", "qu’", "il"]]
        );
        assert_eq!(parts("'n man", Lang::Af), [["'n", "man"]]);
        assert_eq!(parts("İstanbul'a", Lang::Tr), [["İstanbul'a"]]);
        assert_eq!(parts("धर्म क्षेत्र", Lang::Hi), [["धर्म", "क्षेत्र"]]);
        assert_eq!(parts("我在PDF中", Lang::Zh), [["我", "在", "PDF", "中"]]);
    }

    #[test]
    fn code_and_addresses_are_one_token() {
        assert_eq!(
            parts("See https://a.b/c?d=e. and `a the the b`", Lang::En),
            [
                vec!["See", "https://a.b/c?d=e", "."],
                vec!["and", "`a the the b`"]
            ]
        );
        assert_eq!(
            parts("$x the the y$ is", Lang::En),
            [["$x the the y$", "is"]]
        );
        assert_eq!(parts("mail a@b.ch now", Lang::En)[0].len(), 3);
        assert_eq!(parts("Ende.Anfang", Lang::De)[0].len(), 3);
    }
}
