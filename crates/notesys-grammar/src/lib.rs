//! Grammar checking on this computer, in the twenty languages of the app.
//!
//! [`Checker::check`] reads one paragraph and returns what it found. The rules of a language are
//! unpacked the first time a text in it is checked. How much is found differs a lot from language to
//! language, see `README.md`.

mod checks;
mod detect;
mod german;
mod germanic;
#[doc(hidden)]
pub mod lexicon;
mod pack;
mod regex;
mod romance;
mod scripts;
mod slavic;
mod spell;
mod token;

pub use detect::detect;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

macro_rules! languages {
    ($($name:ident $code:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Lang { $($name),* }

        impl Lang {
            pub const ALL: &'static [Lang] = &[$(Lang::$name),*];

            pub fn code(self) -> &'static str {
                match self { $(Lang::$name => $code),* }
            }

            fn packed(self) -> &'static [u8] {
                match self { $(Lang::$name => include_bytes!(concat!(env!("OUT_DIR"), "/", $code, ".z"))),* }
            }

            fn words_packed(self) -> &'static [u8] {
                match self { $(Lang::$name => include_bytes!(concat!(env!("OUT_DIR"), "/", $code, ".words.z"))),* }
            }
        }
    };
}

languages! {
    En "en" De "de" Fr "fr" Es "es" It "it" Pt "pt" Nl "nl" Pl "pl" Ru "ru" Tr "tr"
    Af "af" Ar "ar" Ur "ur" Hi "hi" Pa "pa" Ta "ta" Te "te" Ja "ja" Ko "ko" Zh "zh"
}

impl Lang {
    /// By the first letters of a name like "de-CH".
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.split(['-', '_']).next().unwrap_or(code);
        Self::ALL
            .iter()
            .copied()
            .find(|l| l.code().eq_ignore_ascii_case(code))
    }
}

/// What a rule is about. These can be switched off one by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// Words that do not go together: "the books is".
    Agreement,
    /// Mixed-up words and set phrases: "could of".
    Phrases,
    Commas,
    Capitals,
    /// Spaces, brackets and other marks.
    Marks,
    /// Misspelled words and missing diacritics.
    Spelling,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Agreement,
        Self::Phrases,
        Self::Commas,
        Self::Capitals,
        Self::Marks,
        Self::Spelling,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Agreement => "agreement",
            Self::Phrases => "phrases",
            Self::Commas => "commas",
            Self::Capitals => "capitals",
            Self::Marks => "marks",
            Self::Spelling => "spelling",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The place in the paragraph, in bytes.
    pub range: Range<usize>,
    pub lang: Lang,
    pub rule: &'static str,
    pub group: Group,
    /// Why, in the language of the text. May be empty.
    pub say: &'static str,
    /// What could stand there instead, the best first. May be empty.
    pub to: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub groups_off: Vec<Group>,
    pub rules_off: HashSet<String>,
    /// Suggest "ss" and never "ß". It is also understood from the text.
    pub swiss: bool,
}

/// The rules of a language, unpacked on first use.
pub fn pack(lang: Lang) -> &'static pack::Pack {
    static PACKS: [OnceLock<pack::Pack>; Lang::ALL.len()] =
        [const { OnceLock::new() }; Lang::ALL.len()];
    PACKS[lang as usize].get_or_init(|| {
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::ZlibDecoder::new(lang.packed()),
            &mut text,
        )
        .expect("the rules are part of the program");
        // They stay until the program ends, once for each language.
        pack::Pack::read(text.leak(), lang).0
    })
}

/// Checks paragraphs and remembers what it has read, so that only a changed one is read again.
#[derive(Default)]
pub struct Checker {
    options: Options,
    tokens: token::Tokens,
    hits: Vec<pack::Hit>,
    scratch: pack::Scratch,
    known: HashMap<(u64, Option<Lang>), CachedParagraph>,
    order: VecDeque<(u64, Option<Lang>)>,
    known_bytes: usize,
}

struct CachedParagraph {
    text: Box<str>,
    found: Arc<[Finding]>,
    cost: usize,
}

// Bound the retained text and suggestions in addition to the number of entries.
const CACHE_BYTES: usize = 8 * 1024 * 1024;
const MOST_KNOWN: usize = 20_000;
/// A paragraph longer than this is something else than writing.
const LONGEST: usize = 200_000;

impl Checker {
    pub fn set_options(&mut self, options: &Options) {
        if self.options != *options {
            self.options = options.clone();
            self.known.clear();
            self.order.clear();
            self.known_bytes = 0;
        }
    }

    /// Checks one paragraph. `around` is the language of the text around it.
    pub fn check(&mut self, text: &str, around: Option<Lang>) -> Arc<[Finding]> {
        if text.len() > LONGEST {
            return Arc::new([]);
        }
        let key = {
            use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
            (
                BuildHasherDefault::<DefaultHasher>::default().hash_one(text),
                around,
            )
        };
        if let Some(known) = self.known.get(&key)
            && known.text.as_ref() == text
        {
            return known.found.clone();
        }
        let found: Arc<[Finding]> = match detect(text, around) {
            Some(lang) => self.check_as(text, lang).into(),
            _ => Arc::new([]),
        };
        let cost = text.len()
            + std::mem::size_of::<CachedParagraph>()
            + found
                .iter()
                .map(|f| {
                    std::mem::size_of::<Finding>()
                        + f.to
                            .iter()
                            .map(|s| std::mem::size_of::<String>() + s.capacity())
                            .sum::<usize>()
                })
                .sum::<usize>();
        if cost <= CACHE_BYTES {
            // Hash collisions never return another paragraph's findings. They are extremely rare,
            // so only the collision path needs to remove an entry from the FIFO.
            if let Some(old) = self.known.remove(&key) {
                self.known_bytes -= old.cost;
                self.order.retain(|k| *k != key);
            }
            while self.known.len() >= MOST_KNOWN || self.known_bytes + cost > CACHE_BYTES {
                let Some(old) = self.order.pop_front() else {
                    break;
                };
                if let Some(old) = self.known.remove(&old) {
                    self.known_bytes -= old.cost;
                }
            }
            self.order.push_back(key);
            self.known.insert(
                key,
                CachedParagraph {
                    text: text.into(),
                    found: found.clone(),
                    cost,
                },
            );
            self.known_bytes += cost;
        }
        found
    }

    /// Checks a paragraph in a known language, without looking at what is remembered.
    pub fn check_as(&mut self, text: &str, lang: Lang) -> Vec<Finding> {
        if text.len() > LONGEST {
            return Vec::new();
        }
        let pack = pack(lang);
        let tokens = &mut self.tokens;
        tokens.read(text, lang);
        pack.tag(tokens);
        let hits = &mut self.hits;
        hits.clear();
        let scratch = &mut self.scratch;
        let off = &self.options.rules_off;
        checks::paragraph(pack, lang, text, tokens, hits);
        for &(a, b) in &tokens.sentences {
            let list = &tokens.list[a as usize..b as usize];
            let first_word = list
                .iter()
                .position(|t| !t.is(token::class::PUNCT))
                .unwrap_or(0);
            let s = pack::Sentence {
                text,
                tokens,
                list,
                first_word,
            };
            checks::sentence(pack, lang, &s, hits);
            pack.search(&s, off, scratch, hits);
        }
        if pack.has_phrases() {
            pack.search_phrases(text, off, hits);
        }
        let swiss = lang == Lang::De && (self.options.swiss || german::is_swiss(text));
        let mut found: Vec<Finding> = hits
            .drain(..)
            .filter_map(|mut h| {
                // Phrase rules scan raw text; unlike token patterns they could otherwise
                // suggest editing an address, formula, code span, or linked note.
                let first = tokens.list.partition_point(|t| (t.end as usize) <= h.start);
                if tokens.list[first..]
                    .iter()
                    .take_while(|t| (t.start as usize) < h.end)
                    .any(|t| t.is(token::class::OPAQUE))
                {
                    return None;
                }
                let r = &pack.rules[h.rule as usize];
                let had = &text[h.start..h.end];
                if self.options.groups_off.contains(&r.group) || off.contains(r.id) {
                    return None;
                }
                let any = !h.to.is_empty();
                if lang == Lang::De {
                    // Whether ss or ß is right depends on the country, so it is never the only change.
                    h.to.retain(|t| {
                        !t.contains('ß') || t.replace('ß', "ss") != had.replace('ß', "ss")
                    });
                    if swiss {
                        for t in h.to.iter_mut().filter(|t| t.contains('ß')) {
                            *t = t.replace('ß', "ss");
                        }
                    }
                }
                h.to.retain(|t| t != had);
                // Suggestions are a handful of strings; deduplicate in place instead of
                // allocating a hash table and cloning every suggestion for every finding.
                let mut kept = 0;
                while kept < h.to.len() && kept < 6 {
                    if h.to[..kept].contains(&h.to[kept]) {
                        h.to.remove(kept);
                    } else {
                        kept += 1;
                    }
                }
                h.to.truncate(kept);
                (!any || !h.to.is_empty()).then_some(Finding {
                    range: h.start..h.end,
                    lang,
                    rule: r.id,
                    group: r.group,
                    say: r.say,
                    to: h.to,
                })
            })
            .collect();
        // Reuse ordinary hit buffers without retaining a large, one-off paragraph allocation.
        if hits.capacity() > 4096 {
            hits.shrink_to(1024);
        }
        // One finding for a place: the first one, then the longest, then the one of the first rule.
        found.sort_by_key(|f| (f.range.start, usize::MAX - f.range.end));
        let mut end = 0;
        found.retain(|f| {
            let free = f.range.start >= end;
            if free {
                end = f.range.end;
            }
            free
        });
        found
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn paragraph_cache_is_bounded_and_invalidated_by_options() {
        let mut checker = Checker::default();
        let first = checker.check("This is is a test.", Some(Lang::En));
        let again = checker.check("This is is a test.", Some(Lang::En));
        assert!(Arc::ptr_eq(&first, &again));
        // Short, distinct opaque paragraphs avoid costly linguistic work while exercising cache.
        for i in 0..MOST_KNOWN + 32 {
            let text = format!("https://example.org/{i}");
            checker.check(&text, None);
        }
        assert!(checker.known.len() <= MOST_KNOWN);
        assert!(checker.known_bytes <= CACHE_BYTES);
        assert_eq!(checker.order.len(), checker.known.len());
        checker.check(&"x".repeat(LONGEST + 1), Some(Lang::En));
        assert!(checker.known.len() <= MOST_KNOWN);
        let mut options = Options::default();
        options.swiss = !options.swiss;
        checker.set_options(&options);
        assert_eq!(checker.known_bytes, 0);
        assert!(checker.known.is_empty() && checker.order.is_empty());
    }

    #[test]
    fn context_sensitive_repeats_and_cjk_periods() {
        let mut checker = Checker::default();
        assert!(
            checker
                .check_as("This is is a test.", Lang::En)
                .iter()
                .any(|f| f.rule == "double")
        );
        assert!(
            !checker
                .check_as("What it is is a test.", Lang::En)
                .iter()
                .any(|f| f.rule == "double")
        );
        for (lang, bad, good) in [
            (Lang::Ta, "இது இது ஒரு சோதனை.", "இது ஒரு சோதனை."),
            (Lang::Te, "ఇది ఇది పరీక్ష.", "ఇది పరీక్ష."),
            (
                Lang::Ko,
                "이것은 이것은 테스트입니다.",
                "이것은 테스트입니다.",
            ),
            (Lang::Ja, "これはテストです。。", "これはテストです。"),
            (Lang::Zh, "这是测试。。", "这是测试。"),
        ] {
            assert!(!checker.check_as(bad, lang).is_empty(), "{lang:?}");
            assert!(checker.check_as(good, lang).is_empty(), "{lang:?}");
        }
    }

    #[test]
    fn all_language_packs_are_valid() {
        for &lang in Lang::ALL {
            let mut text = String::new();
            std::io::Read::read_to_string(
                &mut flate2::read::ZlibDecoder::new(lang.packed()),
                &mut text,
            )
            .unwrap();
            let (_, errors) = pack::Pack::read(text.leak(), lang);
            assert!(errors.is_empty(), "{}: {errors:?}", lang.code());
        }
    }

    #[test]
    fn all_languages_check_unicode_without_invalid_ranges() {
        let mut checker = Checker::default();
        for (lang, text) in Lang::ALL.iter().zip([
            "This is is a test.",
            "Das ist ist ein Test.",
            "Le le chat.",
            "El el gato.",
            "Il il gatto.",
            "O o gato.",
            "De de kat.",
            "To to jest kot.",
            "Это это кот.",
            "Bu bu bir kedi.",
            "Die die kat.",
            "هذا هذا اختبار.",
            "یہ یہ ایک جملہ ہے۔",
            "यह यह वाक्य है।",
            "ਇਹ ਇਹ ਵਾਕ ਹੈ।",
            "இது இது சோதனை.",
            "ఇది ఇది పరీక్ష.",
            "これはテストです。",
            "이것은 테스트입니다.",
            "这是测试。",
        ]) {
            for found in checker.check_as(text, *lang) {
                assert!(
                    text.get(found.range.clone()).is_some(),
                    "{lang:?}: {found:?}"
                );
            }
        }
    }
}
