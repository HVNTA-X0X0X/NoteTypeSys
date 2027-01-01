//! Checks that are easier to write as code than as patterns: marks and spaces in every language, and
//! "a" or "an" in English.

use crate::detect::is_small_word;
use crate::lexicon::en;
use crate::pack::{Hit, Pack, RuleInfo, Sentence};
use crate::token::{Tokens, class::*, is_unspaced};
use crate::{Group, Lang};

const RULES: [(&str, Group); 46] = [
    ("double", Group::Phrases),
    ("space_before", Group::Marks),
    ("space_after", Group::Marks),
    ("spaces", Group::Marks),
    ("mark_twice", Group::Marks),
    ("bracket", Group::Marks),
    ("start", Group::Capitals),
    ("script_mark", Group::Marks),
    ("script_letter", Group::Phrases),
    ("question", Group::Marks),
    ("spelling", Group::Spelling),
    ("en.a_an", Group::Agreement),
    ("de.article", Group::Agreement),
    ("de.case_after_preposition", Group::Agreement),
    ("de.adjective", Group::Agreement),
    ("de.verb", Group::Agreement),
    ("de.plural_verb", Group::Agreement),
    ("de.number", Group::Agreement),
    ("de.perfect", Group::Agreement),
    ("de.noun_capital", Group::Capitals),
    ("de.verb_as_noun", Group::Capitals),
    ("de.comma", Group::Commas),
    ("fr.agreement", Group::Agreement),
    ("fr.participle", Group::Agreement),
    ("fr.diacritic", Group::Phrases),
    ("es.agreement", Group::Agreement),
    ("es.diacritic", Group::Phrases),
    ("it.agreement", Group::Agreement),
    ("pt.agreement", Group::Agreement),
    ("pt.diacritic", Group::Phrases),
    ("nl.agreement", Group::Agreement),
    ("af.agreement", Group::Agreement),
    ("pl.agreement", Group::Agreement),
    ("ru.agreement", Group::Agreement),
    ("ru.orthography", Group::Phrases),
    ("tr.orthography", Group::Phrases),
    ("ar.hamza", Group::Phrases),
    ("ar.agreement", Group::Agreement),
    ("ur.agreement", Group::Agreement),
    ("hi.agreement", Group::Agreement),
    ("pa.agreement", Group::Agreement),
    ("ta.agreement", Group::Agreement),
    ("te.agreement", Group::Agreement),
    ("ja.orthography", Group::Phrases),
    ("ko.orthography", Group::Phrases),
    ("zh.confusion", Group::Phrases),
];

pub fn rules() -> Vec<RuleInfo> {
    RULES
        .iter()
        .map(|&(id, group)| RuleInfo { id, group, say: "" })
        .collect()
}

/// The number of a rule in [`RULES`].
pub fn number(id: &str) -> u16 {
    RULES.iter().position(|r| r.0 == id).expect("a rule") as u16
}

pub fn hit(
    out: &mut Vec<Hit>,
    id: &str,
    range: std::ops::Range<usize>,
    to: impl IntoIterator<Item = String>,
) {
    out.push(Hit {
        rule: number(id),
        start: range.start,
        end: range.end,
        to: to.into_iter().collect(),
    });
}

fn has_cases(lang: Lang) -> bool {
    !matches!(
        lang,
        Lang::Ar
            | Lang::Ur
            | Lang::Hi
            | Lang::Pa
            | Lang::Ta
            | Lang::Te
            | Lang::Ja
            | Lang::Ko
            | Lang::Zh
    )
}

pub fn paragraph(pack: &Pack, lang: Lang, text: &str, tokens: &Tokens, out: &mut Vec<Hit>) {
    let list = &tokens.list;
    let word = |i: usize| &text[list[i].range()];
    let mut open: Vec<usize> = Vec::new();
    for (i, t) in list.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| &list[b]);
        let next = list.get(i + 1);
        // Two spaces between words. More of them, or several times, is a layout made with spaces.
        if let Some(b) = before
            && t.start - b.end == 2
            && &text[b.range().end..t.range().start] == "  "
            && b.is(WORD)
            && t.is(WORD)
        {
            hit(
                out,
                "spaces",
                b.range().end..t.range().start,
                [" ".to_owned()],
            );
        }
        if t.is(WORD) || t.is(NUM) {
            // "Haus,Garten"
            if let Some(m) = before
                && t.is(TIGHT)
                && t.is(WORD)
                && m.is(PUNCT)
                && i >= 2
                && list[i - 2].is(WORD)
                && m.is(TIGHT)
                && list[i - 2].end - list[i - 2].start > 1
                && t.end - t.start > 1
                && !is_unspaced(word(i).chars().next().unwrap())
            {
                let mark = word(i - 1);
                let ends = mark == "."
                    && t.is(CAP)
                    && !list[i - 2].is(CAP)
                    && is_small_word(lang, tokens.low(t));
                if matches!(mark, "," | ";" | "\u{60c}" | "؛" | "।" | "۔") || ends {
                    hit(out, "space_after", m.range(), [format!("{mark} ")]);
                }
            }
            continue;
        }
        if !t.is(PUNCT) {
            continue;
        }
        let mark = word(i);
        match mark {
            "(" | "[" => open.push(i),
            ")" | "]" => {
                let pair = if mark == ")" { "(" } else { "[" };
                match open.iter().rposition(|&o| word(o) == pair) {
                    Some(o) => open.truncate(o),
                    // "a) first", "1) first" and ":)" are fine.
                    None => {
                        let item =
                            i < 3 || before.is_some_and(|b| b.end - b.start <= 2 || !b.is(WORD));
                        if !item && next.is_none_or(|n| n.is(PUNCT) || !n.is(TIGHT)) {
                            hit(out, "bracket", t.range(), []);
                        }
                    }
                }
            }
            _ => {}
        }
        let Some(b) = before else { continue };
        let spaced = if lang == Lang::Fr { ",." } else { ",.;:!?" };
        let alone = next.is_none_or(|n| !n.is(TIGHT));
        if !t.is(TIGHT) && spaced.contains(mark) && alone && b.is(WORD) && t.start - b.end <= 2 {
            hit(
                out,
                "space_before",
                b.range().end..t.range().end,
                [mark.to_owned()],
            );
        }
        if matches!(mark, "," | ";" | "\u{60c}" | "，" | "、" | "。") && word(i - 1) == mark {
            hit(
                out,
                "mark_twice",
                b.range().start..t.range().end,
                [mark.to_owned()],
            );
        }
        // The marks of another script.
        let arabic = |s: &str| {
            s.chars()
                .next()
                .is_some_and(|c| ('\u{621}'..='\u{6d3}').contains(&c))
        };
        let own = match (lang, mark) {
            (Lang::Ar | Lang::Ur, ",") => "\u{60c}",
            (Lang::Ar | Lang::Ur, ";") => "؛",
            (Lang::Ar | Lang::Ur, "?") => "؟",
            (Lang::Zh, ",") => "，",
            _ => "",
        };
        if !own.is_empty() {
            let after = next.map_or("", |n| &text[n.range()]);
            let fits = |s: &str| {
                if lang == Lang::Zh {
                    s.chars().next().is_some_and(is_unspaced)
                } else {
                    arabic(s)
                }
            };
            if fits(word(i - 1)) && (fits(after) || next.is_none()) {
                hit(out, "script_mark", t.range(), [own.to_owned()]);
            }
        }
    }
    // An opening bracket without its other half, in a paragraph that is finished.
    if let [one] = open[..]
        && list
            .last()
            .is_some_and(|l| matches!(&text[l.range()], "." | "!" | "?" | "।" | "۔"))
        && list.get(one + 1).is_some_and(|n| n.is(TIGHT) && n.is(WORD))
    {
        hit(out, "bracket", list[one].range(), []);
    }
    if lang == Lang::Ur {
        for t in list.iter().filter(|t| t.is(WORD)) {
            let w = &text[t.range()];
            if w.contains(['ي', 'ك', 'ى']) {
                hit(
                    out,
                    "script_letter",
                    t.range(),
                    [w.replace(['ي', 'ى'], "ی").replace('ك', "ک")],
                );
            }
        }
    }
    if has_cases(lang) {
        for pair in tokens.sentences.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let first = &list[b.0 as usize];
            let last = &list[a.1 as usize - 1];
            let end = &list[(a.1 as usize).saturating_sub(2)];
            if a.1 - a.0 >= 4
                && matches!(&text[last.range()], "." | "?" | "!")
                && end.is(WORD)
                && end.is(LOW)
                && end.end - end.start >= 3
                && first.is(LOW)
                && !first.is(ODD)
                && first.start - last.end == 1
                && is_small_word(lang, tokens.low(first))
                // After "?" and "!" the sentence may go on: "Was? fragte er."
                && &text[last.range()] == "."
            {
                let w = &text[first.range()];
                let up = if lang == Lang::Tr && w.starts_with('i') {
                    format!("İ{}", &w[1..])
                } else {
                    crate::lexicon::upper_first(w)
                };
                hit(out, "start", first.range(), [up]);
            }
        }
    }
    let _ = pack;
}

pub fn sentence(pack: &Pack, lang: Lang, s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let all = pack.double.contains("*");
    for i in 1..s.list.len() {
        let (a, b) = (&s.list[i - 1], &s.list[i]);
        // The repeated copula is normal in "what it is is ...", but not after a
        // stand-alone subject at the beginning of a sentence.
        let copula = lang == Lang::En
            && i == s.first_word + 2
            && s.low(i) == "is"
            && matches!(s.low(s.first_word), "this" | "that" | "it" | "he" | "she");
        // Keep the broad repeat lists conservative: these demonstratives are a
        // likely editing slip specifically at the start of an ordinary sentence.
        let demonstrative = i == s.first_word + 1
            && match lang {
                Lang::Ta => matches!(s.low(i), "இது" | "அது" | "இவை" | "அவை"),
                Lang::Te => matches!(s.low(i), "ఇది" | "అది" | "ఇవి" | "అవి"),
                Lang::Ko => matches!(s.low(i), "이것은" | "그것은" | "저것은"),
                _ => false,
            };
        if a.is(WORD)
            && b.is(WORD)
            && !b.is(TIGHT)
            && s.low(i) == s.low(i - 1)
            // "Baden Baden", "that that"
            && (b.is(LOW) || s.word(i - 1) == s.word(i) && is_small_word(lang, s.low(i)))
            && b.end - b.start > 1
            && (copula || demonstrative || if all { !pack.lists.get("twice").is_some_and(|l| l.contains(&s.low(i))) } else { pack.double.contains(s.low(i)) })
            && (i < 2 || s.low(i - 2) != s.low(i))
            && s.low(i + 1) != s.low(i)
        {
            hit(
                out,
                "double",
                a.range().start..b.range().end,
                [s.word(i - 1).to_owned()],
            );
        }
    }
    match lang {
        Lang::En => a_or_an(s, out),
        Lang::De => crate::german::sentence(pack, s, out),
        Lang::Fr | Lang::It | Lang::Pt => crate::romance::check(lang, s, out),
        Lang::Nl | Lang::Af => crate::germanic::check(lang, s, out),
        Lang::Pl | Lang::Ru => crate::slavic::check(lang, s, out),
        Lang::Es => {
            let asks = s.list.last().is_some_and(|t| &s.text[t.range()] == "?");
            let first = s.first_word;
            if asks
                && first == 0
                && !s.list.iter().any(|t| &s.text[t.range()] == "¿")
                && matches!(
                    s.low(0),
                    "qué"
                        | "cómo"
                        | "dónde"
                        | "cuándo"
                        | "quién"
                        | "quiénes"
                        | "cuál"
                        | "cuáles"
                        | "cuánto"
                        | "cuántos"
                )
            {
                hit(
                    out,
                    "question",
                    s.list[0].range(),
                    [format!("¿{}", s.word(0))],
                );
            }
            crate::romance::check(lang, s, out);
        }
        Lang::Tr
        | Lang::Ar
        | Lang::Ur
        | Lang::Hi
        | Lang::Pa
        | Lang::Ta
        | Lang::Te
        | Lang::Ja
        | Lang::Ko
        | Lang::Zh => crate::scripts::check(lang, s, out),
    }
    crate::spell::check_sentence(pack, lang, s, out);
}

fn a_or_an(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    for i in 0..s.list.len().saturating_sub(1) {
        let an = match s.low(i) {
            "a" => false,
            "an" => true,
            _ => continue,
        };
        let (t, n) = (&s.list[i], &s.list[i + 1]);
        let next = s.low(i + 1);
        if t.is(CAP) && i != s.first_word
            || t.is(TIGHT)
                && i > 0
                && s.low(i - 1) != "\""
                && s.low(i - 1) != "\u{201c}"
                && s.low(i - 1) != "("
            || !n.is(WORD)
            || n.is(TIGHT)
            || n.is(ODD)
            || next.len() < 3
            || n.tags & 0xffff == 0
            || n.tags & (en::PREP | en::CONJ | en::PRON) != 0
                && !matches!(
                    next,
                    "under" | "other" | "inside" | "outside" | "opposite" | "one"
                )
            || matches!(next, "are" | "also" | "and" | "is")
        {
            continue;
        }
        let Some(vowel) = vowel_sound(next) else {
            continue;
        };
        if vowel != an {
            let right = if vowel { "an" } else { "a" };
            let right = if t.is(CAP) {
                crate::lexicon::upper_first(right)
            } else {
                right.into()
            };
            hit(out, "en.a_an", t.range(), [right]);
        }
    }
}

/// Whether the word starts with the sound of a vowel, if that is certain.
fn vowel_sound(w: &str) -> Option<bool> {
    let any = |list: &[&str]| list.iter().any(|p| w.starts_with(p));
    if any(&["hour", "honest", "honor", "honour", "heir"]) {
        return Some(true);
    }
    // "an historic" and "an herb" are both written.
    if any(&[
        "hist", "herb", "hotel", "hab", "hallu", "hyst", "homage", "uto", "uri", "urol", "uvul",
        "ut", "ur", "us",
    ]) && !any(&[
        "urg", "urb", "util", "use", "usu", "usa", "uter", "utt", "ush", "up",
    ]) {
        return None;
    }
    if any(&[
        "eu", "ew", "one", "once", "ubiq", "uk", "use", "usu", "usa", "uten", "util", "ufo",
    ]) && w != "oneself"
        && !any(&["oner"])
    {
        return Some(false);
    }
    if w.starts_with("uni") {
        return Some(any(&["unin", "unim", "unident", "unint"]));
    }
    match w.as_bytes()[0] {
        b'a' | b'e' | b'i' | b'o' | b'u' => Some(true),
        b'b'..=b'z' => Some(false),
        _ => None,
    }
}
