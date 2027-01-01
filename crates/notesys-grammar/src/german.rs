//! German: articles, endings, verb forms, capitals of nouns and commas.
//!
//! Each check speaks up only when the noun has one certain gender, and is silent where "der", "die"
//! or "das" may be a pronoun. Cases that stay open are missed on purpose.

use crate::checks::hit;
use crate::lexicon::{Lexicon, de, upper_first};
use crate::pack::{Hit, Pack, Sentence};
use crate::token::class::*;

/// Whether a text is written the Swiss way: words with "ss" for "ß" and no "ß".
pub fn is_swiss(text: &str) -> bool {
    !text.contains('ß')
        && text.split(|c: char| !c.is_alphabetic()).any(|w| {
            let l = w.to_lowercase();
            matches!(
                l.as_str(),
                "ausser"
                    | "ausserdem"
                    | "draussen"
                    | "bloss"
                    | "fuss"
                    | "füsse"
                    | "spass"
                    | "liess"
                    | "schliesslich"
            ) || [
                "strasse",
                "heiss",
                "gross",
                "gröss",
                "weiss",
                "schliess",
                "fleiss",
                "regelmäss",
                "massnahm",
                "dreiss",
                "grüss",
            ]
            .iter()
            .any(|p| l.contains(p))
        })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// der, die, das
    Definite,
    /// dieser, jeder, welcher
    This,
    /// ein, kein, mein
    One,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    Nominative,
    Accusative,
    Dative,
}
use Case::{Accusative, Dative, Nominative};

const STEMS: [&str; 8] = [
    "ein", "kein", "mein", "dein", "sein", "unser", "euer", "eur",
];

/// An article: its kind, its stem and its ending.
fn article(low: &str) -> Option<(Kind, &str, &str)> {
    if let Some(end) = match low {
        "der" => Some("er"),
        "die" => Some("e"),
        "das" => Some("es"),
        "dem" => Some("em"),
        "den" => Some("en"),
        _ => None,
    } {
        return Some((Kind::Definite, "d", end));
    }
    for stem in ["dies", "jed", "jen", "welch"] {
        if let Some(end @ ("er" | "e" | "es" | "em" | "en")) = low.strip_prefix(stem) {
            return Some((Kind::This, stem, end));
        }
    }
    if let Some(end @ ("er" | "e" | "es" | "em" | "en")) = low.strip_prefix("ihr") {
        return Some((Kind::One, "ihr", end));
    }
    STEMS.iter().find_map(|stem| {
        let end = low.strip_prefix(stem)?;
        let bare = end.is_empty() && *stem != "eur";
        (bare || matches!(end, "er" | "e" | "es" | "em" | "en")).then_some((Kind::One, *stem, end))
    })
}

/// The genders and numbers that an article can stand before.
fn fits(kind: Kind, stem: &str, end: &str) -> u32 {
    let many = if stem == "ein" || stem == "jed" {
        0
    } else {
        de::PL
    };
    match (kind, end) {
        (_, "er") if kind == Kind::One => de::F | many,
        (_, "er") => de::M | de::F | many,
        (_, "e") => de::F | many,
        (Kind::One, "") => de::M | de::N,
        // "eines", "dieses" are the genitive too, but then the noun has an ending or is weak.
        (Kind::One, "es") => de::GEN,
        (_, "es") => de::N,
        (_, "em") => de::M | de::N,
        (_, "en") => de::M | many,
        _ => u32::MAX,
    }
}

/// The article for a gender and a case.
fn decline(kind: Kind, stem: &str, gender: u32, case: Case) -> Option<String> {
    let end = match (gender, case) {
        (de::M, Nominative) if kind == Kind::One => "",
        (de::N, Nominative | Accusative) if kind == Kind::One => "",
        (de::M, Nominative) => "er",
        (de::M, Accusative) => "en",
        (de::M | de::N, Dative) => "em",
        (de::F | de::PL, Nominative | Accusative) => "e",
        (de::F, Dative) => "er",
        (de::N, _) => "es",
        (de::PL, Dative) => "en",
        _ => return None,
    };
    if gender == de::PL && matches!(stem, "ein" | "jed") {
        return None;
    }
    Some(if kind == Kind::Definite {
        match end {
            "e" => "die".into(),
            "es" => "das".into(),
            e => format!("d{e}"),
        }
    } else {
        match (stem, end) {
            ("euer" | "eur", "") => "euer".into(),
            ("euer", e) => format!("eur{e}"),
            (s, e) => format!("{s}{e}"),
        }
    })
}

/// The gender of a noun that is certainly singular, or [`de::PL`] if it is certainly plural.
fn gender(tags: u32) -> Option<u32> {
    let g = tags & (de::M | de::F | de::N | de::PL);
    (g.count_ones() == 1 && tags & (de::GEN | de::EITHER) == 0).then_some(g)
}

const DATIVE: [&str; 6] = ["mit", "von", "aus", "bei", "zu", "nach"];
const ACCUSATIVE: [&str; 4] = ["für", "ohne", "gegen", "durch"];
const BEFORE_NOUN: [&str; 24] = [
    "mit", "von", "aus", "bei", "zu", "nach", "für", "ohne", "gegen", "durch", "in", "an", "auf",
    "über", "unter", "vor", "hinter", "neben", "zwischen", "um", "wegen", "während", "trotz",
    "seit",
];

struct Phrase {
    kind: Kind,
    stem: &'static str,
    end: &'static str,
    /// Its place, that of the adjective and that of the noun.
    at: usize,
    adjective: Option<usize>,
    noun: usize,
}

fn stay(s: &str) -> &'static str {
    // The few stems and endings, as constants.
    const ALL: [&str; 20] = [
        "", "er", "e", "es", "em", "en", "d", "dies", "jed", "jen", "welch", "ihr", "ein", "kein",
        "mein", "dein", "sein", "unser", "euer", "eur",
    ];
    ALL.iter().find(|a| **a == s).copied().unwrap_or("")
}

/// An article, perhaps an adjective, and a noun.
fn noun_phrase(s: &Sentence<'_>, at: usize) -> Option<Phrase> {
    if !s.has(at, WORD) || s.has(at, ODD) {
        return None;
    }
    let (kind, stem, end) = article(s.low(at))?;
    let is_adjective = |i: usize| {
        s.has(i, LOW)
            && s.has(i, de::ADJ)
            && !s.has(i, TIGHT)
            && s.low(i).ends_with(['e', 'n', 'r', 's', 'm'])
    };
    let adjective = is_adjective(at + 1).then_some(at + 1);
    let noun = at + 1 + usize::from(adjective.is_some());
    let good = s.has(noun, WORD)
        && s.has(noun, CAP)
        && !s.has(noun, ODD | TIGHT)
        && s.has(noun, de::NOUN)
        // "die Haus- und Gartenarbeit", "der Film Verlag", "das Kind/die Kinder"
        && !s.has(noun + 1, CAP)
        && !matches!(s.low(noun + 1), "-" | "/" | "'" | "\u{2013}" | "&")
        // Titles before a name stand apart from the article.
        && !matches!(s.low(noun), "frau" | "herr" if s.has(noun + 1, CAP));
    good.then(|| Phrase {
        kind,
        stem: stay(stem),
        end: stay(end),
        at,
        adjective,
        noun,
    })
}

/// Whether "der", "die", "das" at this place may be a pronoun: "die Frau, der Hans half".
fn may_be_pronoun(s: &Sentence<'_>, p: &Phrase) -> bool {
    let before = |n: usize| p.at.checked_sub(n).map_or("", |i| s.low(i));
    if before(1) == "," || before(2) == "," && BEFORE_NOUN.contains(&before(1)) {
        return p.kind != Kind::One;
    }
    let verb_after = s.has(p.noun + 1, de::VERB | de::PART);
    match (p.kind, p.end) {
        (Kind::One, "er" | "en" | "em" | "es") | (Kind::This, _) => {
            // "wenn einer Auto fährt"
            p.stem != "sein" && p.stem != "ihr" && verb_after && (p.at != s.first_word)
        }
        (Kind::One, _) => false,
        _ => {
            let starts = p.at == s.first_word || BEFORE_NOUN.contains(&before(1));
            // "Das Spass macht", "ist das Musik", "weil die Angst hat"
            (!starts && (verb_after || p.end == "es" || s.has(p.noun, de::MASSE)))
                || p.end == "es" && s.has(p.noun, de::MASSE)
        }
    }
}

const TWO_WAY: [&str; 9] = [
    "in", "an", "auf", "über", "unter", "vor", "hinter", "neben", "zwischen",
];
const STATIC_VERBS: [&str; 13] = [
    "sein", "stehen", "liegen", "sitzen", "bleiben", "wohnen", "leben", "spielen", "arbeiten",
    "schlafen", "ruhen", "befinden", "parken",
];
const MOTION_VERBS: [&str; 16] = [
    "gehen", "kommen", "fahren", "laufen", "fliegen", "springen", "stellen", "legen", "setzen",
    "bringen", "tragen", "werfen", "ziehen", "schieben", "führen", "fallen",
];

fn two_way_case(pack: &Pack, s: &Sentence<'_>, prep_idx: usize) -> Option<Case> {
    let Lexicon::De(g) = &pack.lexicon else {
        return None;
    };
    for i in (0..prep_idx).rev() {
        let low = s.low(i);
        if matches!(low, "," | ";" | ":" | "(" | ")" | "und" | "oder" | "aber") {
            break;
        }
        let Some(v) = g.verb_of(low) else {
            continue;
        };
        let inf = v[0].as_str();
        if STATIC_VERBS.contains(&inf) || (matches!(inf, "hängen" | "stecken") && i + 1 == prep_idx)
        {
            return Some(Dative);
        }
        if MOTION_VERBS.contains(&inf) {
            return Some(Accusative);
        }
    }
    None
}

/// Stricter verb check used when article gender already matches the noun, to avoid
/// false positives on motion-at-location clauses and idiomatic expressions.
fn strict_two_way_case(pack: &Pack, s: &Sentence<'_>, prep_idx: usize) -> Option<Case> {
    let Lexicon::De(g) = &pack.lexicon else {
        return None;
    };
    for i in (0..prep_idx).rev() {
        let low = s.low(i);
        if matches!(low, "," | ";" | ":" | "(" | ")" | "und" | "oder" | "aber") {
            break;
        }
        let Some(v) = g.verb_of(low) else {
            continue;
        };
        let inf = v[0].as_str();
        if matches!(inf, "stehen" | "liegen" | "sitzen")
            || (matches!(inf, "hängen" | "stecken") && i + 1 == prep_idx)
        {
            return Some(Dative);
        }
        if matches!(inf, "stellen" | "legen" | "setzen") {
            return Some(Accusative);
        }
    }
    None
}

pub fn sentence(pack: &Pack, s: &Sentence<'_>, out: &mut Vec<Hit>) {
    for at in 0..s.list.len() {
        phrase(pack, s, at, out);
    }
    verbs(pack, s, out);
    numbers(s, out);
    perfect(s, out);
    capitals(s, out);
    commas(s, out);
}

fn phrase(pack: &Pack, s: &Sentence<'_>, at: usize, out: &mut Vec<Hit>) {
    let Some(p) = noun_phrase(s, at) else { return };
    let noun = s.list[p.noun].tags;
    let Some(g) = gender(noun) else { return };
    let word = s.word(p.at);
    let cased = |w: String| if s.has(p.at, CAP) { upper_first(&w) } else { w };
    let before = p.at.checked_sub(1).map_or("", |i| s.low(i));
    let place = s.list[p.at].range();
    let low = s.low(p.noun);
    // "ein Uhr", "mit ein Grund"
    if s.has(p.noun, de::UNIT) || low == "grund" && before == "mit" {
        return;
    }
    let singular = g != de::PL;
    let relative = may_be_pronoun(s, &p);
    let wrong = fits(p.kind, p.stem, p.end) & g == 0;
    // "am Ende des Tag" has the wrong noun, not the wrong article.
    if wrong && !relative && !(p.kind == Kind::One && p.end == "es") {
        let cases: &[Case] = if DATIVE.contains(&before) {
            &[Dative]
        } else if ACCUSATIVE.contains(&before) {
            &[Accusative]
        } else if TWO_WAY.contains(&before) {
            match two_way_case(pack, s, p.at - 1) {
                Some(Dative) => &[Dative, Accusative],
                Some(Accusative) => &[Accusative, Dative],
                None | Some(Nominative) => match p.end {
                    "em" => &[Dative],
                    "er" if p.kind == Kind::One => &[Dative],
                    "en" => &[Accusative, Dative],
                    _ => &[Nominative, Accusative],
                },
            }
        } else {
            match p.end {
                "em" => &[Dative],
                "er" if p.kind == Kind::One => &[Dative],
                "en" => &[Accusative, Dative],
                _ => &[Nominative, Accusative],
            }
        };
        // Father and mother stand without an article: "Weiss das Mutter?"
        let kin = matches!(
            low,
            "vater" | "mutter" | "papa" | "mama" | "opa" | "oma" | "gott"
        );
        if !(kin && p.end == "es") {
            let to = cases
                .iter()
                .filter_map(|&c| decline(p.kind, p.stem, g, c))
                .filter(|t| t != s.low(p.at));
            hit(out, "de.article", place, to.map(cased).collect::<Vec<_>>());
        }
        return;
    }
    // "mit das Auto", "für dem Hund"
    let after_comma = p.at >= 2 && s.low(p.at - 2) == ",";
    if !after_comma && !wrong {
        let dative = DATIVE[..5].contains(&before);
        let accusative = ACCUSATIVE.contains(&before);
        let two_way = if !dative && !accusative && TWO_WAY.contains(&before) {
            strict_two_way_case(pack, s, p.at - 1)
        } else {
            None
        };
        let right = |c: Case| decline(p.kind, p.stem, g, c);
        let is = s.low(p.at);
        // A preposition may also belong to the verb before it: "Er macht die Tür zu."
        let bad = if dative {
            !(is.starts_with("eur") || p.end == "er" && g == de::F)
                && right(Dative).is_some_and(|r| r != is)
                && (p.end != "en" || singular)
        } else if accusative {
            matches!(p.end, "em")
                || p.end == "er" && singular && right(Accusative).is_some_and(|r| r != is)
        } else if let Some(expected) = two_way {
            g == de::M
                && singular
                && ((expected == Dative && p.end == "en")
                    || (expected == Accusative && p.end == "em"))
                && right(expected).is_some_and(|r| r != is)
        } else {
            false
        };
        if bad {
            let case = if dative {
                Dative
            } else if accusative {
                Accusative
            } else {
                two_way.unwrap()
            };
            let to = right(case);
            hit(out, "de.case_after_preposition", place, to.map(cased));
            return;
        }
    }
    let Some(a) = p.adjective else { return };
    let adjective = s.low(a);
    let Some((stem, end)) = ["en", "er", "es", "em", "e"].iter().find_map(|e| {
        let stem = adjective.strip_suffix(e)?;
        (s.list[a].tags & de::PART == 0).then_some((stem, *e))
    }) else {
        return;
    };
    // The comparative has another "er" before its ending.
    if relative
        || wrong
        || stem.ends_with("er")
        || matches!(
            stem,
            "ander" | "all" | "viel" | "wenig" | "beid" | "solch" | "manch"
        )
    {
        return;
    }
    let right = match (p.kind, p.end) {
        (Kind::One, "") if g == de::M => "er",
        (Kind::One, "") => "es",
        (Kind::One, "e") if g == de::F => "e",
        (_, "em" | "en") => "en",
        (Kind::Definite | Kind::This, "e") if g == de::F => "e",
        (Kind::Definite | Kind::This, "e") => "en",
        (Kind::Definite | Kind::This, "es") => "e",
        (Kind::Definite | Kind::This, "er") if g == de::M => "e",
        (Kind::Definite | Kind::This, "er") => "en",
        _ => return,
    };
    // After "die" and a plural, "die beste Freunde" and "keine gute Ideen" are left alone unless certain.
    if end != right {
        hit(
            out,
            "de.adjective",
            s.list[a].range(),
            [format!(
                "{}{right}",
                &s.word(a)[..s.word(a).len() - end.len()]
            )],
        );
    }
    let _ = word;
}

fn persons(pack: &Pack, low: &str) -> Option<[String; 4]> {
    let Lexicon::De(g) = &pack.lexicon else {
        return None;
    };
    let v = g.verb_of(low)?;
    // ich, du, er, wir
    let mut forms = [v[1].clone(), v[2].clone(), v[3].clone(), v[0].clone()];
    if v[0] == "sein" {
        forms[3] = "sind".into();
    }
    Some(forms)
}

fn verbs(pack: &Pack, s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let first = s.first_word;
    for i in 0..s.list.len().saturating_sub(1) {
        let v = &s.list[i + 1];
        if !v.is(de::VERB) || !v.is(LOW) || v.is(TIGHT) {
            continue;
        }
        // Of two forms that sound alike nothing is known.
        if v.tags & (de::PART | de::ADJ) != 0 && v.tags & (de::V2 | de::PASTPL) == 0 {
            continue;
        }
        let starts = i == first;
        let (person, right) = match s.low(i) {
            "ich" => (0, de::V1 | de::PAST),
            "du" => (1, de::V2),
            "er" => (2, de::V3 | de::PAST),
            "wir" => (3, de::INF | de::PASTPL),
            _ => continue,
        };
        // "was du bist", "sind" is no infinitive.
        if v.tags & right != 0 || s.low(i + 1) == "sind" && person == 3 {
            continue;
        }
        // In the middle, an infinitive or a plural may follow: "weil ich gehen muss".
        if !starts && v.tags & (de::INF | de::PART | de::PASTPL) != 0 {
            continue;
        }
        // "Wer bin ich?", "Du, komm": the pronoun may belong to the words before it.
        if !starts && i > 0 && s.has(i - 1, de::VERB) {
            continue;
        }
        let Some(forms) = persons(pack, s.low(i + 1)) else {
            continue;
        };
        let past = v.tags & (de::PAST | de::PASTPL) != 0
            || !forms.iter().any(|f| f == s.low(i + 1)) && v.tags & de::V3 == 0;
        if past {
            // Only the present is written out here, so the past goes without a suggestion.
            hit(out, "de.verb", s.list[i].range().start..v.range().end, []);
        } else {
            hit(out, "de.verb", v.range(), [forms[person].clone()]);
        }
    }
    // "Die Kinder spielt im Garten."
    let Some(p) = noun_phrase(s, first) else {
        return;
    };
    let v = p.noun + 1;
    if !s.has(v, de::VERB) || !s.has(v, LOW) || s.has(v, de::PART) {
        return;
    }
    let Some(g) = gender(s.list[p.noun].tags) else {
        return;
    };
    let Some(forms) = persons(pack, s.low(v)) else {
        return;
    };
    let after = s.low(v + 1);
    // What follows must not be able to be the subject.
    let object = after.is_empty()
        || s.has(v + 1, PUNCT)
        || BEFORE_NOUN.contains(&after)
        || matches!(
            after,
            "nicht"
                | "sehr"
                | "gern"
                | "gerne"
                | "immer"
                | "oft"
                | "im"
                | "am"
                | "zum"
                | "zur"
                | "beim"
                | "viel"
                | "schnell"
                | "laut"
                | "schon"
        );
    let subject_later = (v + 1..s.list.len()).any(|i| {
        matches!(
            s.low(i),
            "er" | "sie"
                | "es"
                | "man"
                | "ich"
                | "du"
                | "wir"
                | "ihr"
                | "wer"
                | "niemand"
                | "jemand"
                | "keiner"
        ) || article(s.low(i)).is_some() && !BEFORE_NOUN.contains(&s.low(i - 1))
    });
    let is = s.low(v) == "ist" || s.low(v) == "wird";
    if g == de::PL && p.end == "e" && s.has(v, de::V3) && !s.has(v, de::INF | de::V2P | de::PAST)
        || g == de::PL && p.end == "e" && s.has(v, de::V3) && s.low(v) != "seid"
    {
        if (object || is) && !subject_later && !s.has(v, de::INF) {
            hit(out, "de.plural_verb", s.list[v].range(), [forms[3].clone()]);
        }
    } else if g == de::M
        && (p.end == "er" || p.end.is_empty())
        && (s.has(v, de::INF) || s.low(v) == "sind")
    {
        let to = &forms[2];
        hit(out, "de.plural_verb", s.list[v].range(), [to.clone()]);
    }
}

/// "zwei Buch"
fn numbers(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    for i in 0..s.list.len().saturating_sub(1) {
        let n = &s.list[i + 1];
        let many = matches!(
            s.low(i),
            "zwei"
                | "drei"
                | "vier"
                | "fünf"
                | "sechs"
                | "sieben"
                | "acht"
                | "neun"
                | "zehn"
                | "viele"
                | "mehrere"
        );
        let Some(g) = gender(n.tags) else { continue };
        // "Seite zwei", "um drei Schule"
        let before = i.checked_sub(1).map(|b| &s.list[b]);
        if many
            && g != de::PL
            && n.is(CAP)
            && !n.is(de::UNIT | de::MASSE | ODD | TIGHT)
            && !s.has(i + 2, CAP)
            && !matches!(s.low(i + 2), "-" | "/")
            && !before.is_some_and(|b| {
                b.is(CAP) || matches!(s.low(i - 1), "um" | "gegen" | "nach" | "halb" | "hoch")
            })
        {
            hit(out, "de.number", n.range(), []);
        }
    }
}

/// "Ich habe gegangen."
fn perfect(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    const BE: [&str; 11] = [
        "gegangen",
        "gekommen",
        "geblieben",
        "gewesen",
        "gestorben",
        "aufgestanden",
        "angekommen",
        "eingeschlafen",
        "passiert",
        "verschwunden",
        "aufgewacht",
    ];
    let Some(end) = (0..s.list.len()).find(|&i| BE.contains(&s.low(i))) else {
        return;
    };
    if !s.list.get(end + 1).is_none_or(|n| n.is(PUNCT)) {
        return;
    }
    for i in (0..end).rev() {
        let to = match s.low(i) {
            "habe" => "bin",
            "hast" => "bist",
            "hat" => "ist",
            "haben" => "sind",
            "habt" => "seid",
            "," | "und" | "oder" | ":" | "aber" | "als" | "wie" => return,
            _ if s.has(i, de::VERB | de::PART) && s.has(i, LOW) => return,
            _ => continue,
        };
        // "Was hat er sich dabei gedacht" does not get here, "die Sache hat sich verschwunden" is wrong too.
        hit(
            out,
            "de.perfect",
            s.list[i].range(),
            [if s.has(i, CAP) {
                upper_first(to)
            } else {
                to.to_owned()
            }],
        );
        return;
    }
}

fn capitals(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    for i in 1..s.list.len() {
        let t = &s.list[i];
        if !t.is(WORD)
            || !t.is(LOW)
            || t.is(TIGHT | ODD)
            || !s.has(i - 1, WORD)
            || s.word(i).contains('-')
        {
            continue;
        }
        let before = s.low(i - 1);
        let next_is_noun =
            s.has(i + 1, CAP) || s.has(i + 1, NUM) || matches!(s.low(i + 1), "-" | "/");
        if next_is_noun || t.end - t.start < 3 {
            continue;
        }
        let up = upper_first(s.word(i));
        // "beim spielen"
        if matches!(before, "beim" | "zum" | "vom")
            && t.is(de::INF)
            && t.tags & (de::ADJ | de::PART) == 0
        {
            // "vom spielenden", "beim ersten" are not infinitives.
            hit(out, "de.verb_as_noun", t.range(), [up]);
            continue;
        }
        // "der hund", "meine schwester"
        let other = de::ADJ | de::PART | de::VERB;
        if t.tags & other != 0
            || t.tags & (de::NOUN & !(de::EITHER | de::UNIT | de::GEN)) == 0
            || is_also_small(s.low(i))
        {
            continue;
        }
        let Some((kind, stem, end)) = article(before) else {
            continue;
        };
        if fits(kind, stem, end) & t.tags == 0 || i >= 2 && s.low(i - 2) == "," {
            continue;
        }
        hit(out, "de.noun_capital", t.range(), [up]);
    }
}

/// Nouns that are another word when small, and that the dictionary knows only as nouns.
fn is_also_small(low: &str) -> bool {
    matches!(
        low,
        "morgen"
            | "abend"
            | "mittag"
            | "dank"
            | "statt"
            | "trotz"
            | "laut"
            | "kraft"
            | "zeit"
            | "recht"
            | "schuld"
            | "angst"
            | "leid"
            | "not"
            | "paar"
            | "bisschen"
            | "weg"
            | "heim"
            | "seite"
            | "stand"
            | "satt"
            | "schade"
            | "spitze"
            | "klasse"
            | "ernst"
            | "eigen"
            | "weise"
            | "reise"
            | "seiten"
            | "mal"
            | "ganze"
            | "gerade"
            | "ebene"
            | "kiefer"
            | "deutsch"
            | "englisch"
            | "gleich"
            | "fest"
            | "macht"
            | "folge"
            | "fach"
            | "ort"
            | "orange"
            | "rosa"
            | "stolz"
            | "wert"
            | "teils"
            | "tags"
            | "nachts"
            | "abends"
            | "morgens"
            | "falls"
            | "namens"
            | "mangels"
            | "zwecks"
            | "rings"
            | "eis"
            | "gross"
            | "gut"
            | "kurve"
            | "lang"
            | "rest"
            | "null"
            | "waren"
            | "sein"
            | "hut"
            | "arm"
            | "arme"
            | "armen"
            | "reif"
            | "reifen"
            | "sucht"
            | "taube"
            | "tauben"
            | "würde"
            | "liebe"
            | "lieben"
            | "mut"
            | "kosten"
            | "dichter"
            | "fremde"
            | "alte"
            | "wüste"
            | "glaube"
            | "sorge"
            | "pause"
            | "biss"
            | "fund"
            | "sinne"
            | "wegen"
            | "bar"
            | "schlagen"
            | "folgen"
    )
}

fn commas(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    for i in s.first_word + 2..s.list.len() {
        let (b, t) = (&s.list[i - 1], &s.list[i]);
        if !b.is(WORD) || !t.is(LOW) || t.is(TIGHT) || s.has(i + 1, PUNCT) || i + 2 >= s.list.len()
        {
            continue;
        }
        let before = s.low(i - 1);
        // "nur weil", "und wenn", "als ob": the comma stands before the first of them.
        let joined = matches!(
            before,
            "und"
                | "oder"
                | "aber"
                | "sondern"
                | "denn"
                | "nur"
                | "auch"
                | "gerade"
                | "besonders"
                | "vor"
                | "allem"
                | "eben"
                | "einfach"
                | "schon"
                | "erst"
                | "selbst"
                | "sogar"
                | "nicht"
                | "vielleicht"
                | "wohl"
                | "allein"
                | "teils"
                | "bloss"
                | "bloß"
                | "als"
                | "wie"
                | "ausser"
                | "außer"
                | "immer"
                | "doch"
                | "ja"
                | "zumal"
                | "jedoch"
                | "beziehungsweise"
                | "bzw"
                | "genau"
                | "insbesondere"
                | "vielmehr"
                | "eher"
                | "wahrscheinlich"
                | "hauptsächlich"
                | "meist"
                | "meistens"
                | "zwar"
                | "also"
                | "ohne"
                | "anstatt"
                | "statt"
                | "auf"
                | "so"
                | "bis"
                | "seit"
                | "kaum"
                | "je"
                | "deshalb"
                | "darum"
                | "deswegen"
                | "dann"
                | "da"
                | "etwa"
                | "mal"
                | "jedesmal"
                | "jedes"
                | "natürlich"
                | "lediglich"
                | "ausgerechnet"
                | "vermutlich"
                | "nämlich"
                | "das"
                | "ein"
                | "kein"
                | "dieses"
                | "ebenso"
                | "noch"
                | "mehr"
                | "weniger"
                | "dadurch"
                | "egal"
                | "fragen"
                | "der"
                | "die"
                | "vom"
                | "zum"
                | "im"
                | "wort"
                | "bindewort"
                | "konjunktion"
                | "alles"
                | "wieder"
        );
        let clause = |i: usize| {
            matches!(
                s.low(i),
                "ich"
                    | "du"
                    | "er"
                    | "sie"
                    | "es"
                    | "wir"
                    | "ihr"
                    | "man"
                    | "der"
                    | "die"
                    | "das"
                    | "mein"
                    | "meine"
                    | "dein"
                    | "deine"
                    | "sein"
                    | "seine"
                    | "ihre"
                    | "unser"
                    | "unsere"
                    | "ein"
                    | "eine"
                    | "alle"
                    | "niemand"
                    | "jemand"
                    | "viele"
                    | "dieser"
                    | "diese"
                    | "dieses"
                    | "mir"
                    | "mich"
                    | "sich"
                    | "uns"
                    | "keine"
                    | "kein"
            ) || s.has(i, CAP)
        };
        let content = b.is(de::NOUN | de::VERB | de::PART | de::ADJ)
            || b.is(CAP)
            || matches!(
                before,
                "mich"
                    | "dich"
                    | "sich"
                    | "uns"
                    | "euch"
                    | "ihn"
                    | "mir"
                    | "dir"
                    | "ihm"
                    | "ihnen"
                    | "sicher"
                    | "klar"
                    | "daran"
                    | "darauf"
                    | "darüber"
                    | "davon"
                    | "dafür"
                    | "zurück"
                    | "heute"
                    | "gestern"
                    | "morgen"
                    | "hier"
                    | "dort"
                    | "gern"
                    | "gerne"
                    | "zu"
            );
        let missing = match s.low(i) {
            "weil" | "obwohl" => !joined && content && clause(i + 1),
            "dass" => {
                !joined
                    && clause(i + 1)
                    && (matches!(
                        before,
                        "daran"
                            | "darauf"
                            | "darüber"
                            | "davon"
                            | "dafür"
                            | "sicher"
                            | "klar"
                            | "mir"
                            | "dir"
                            | "ihm"
                            | "uns"
                            | "mich"
                            | "dich"
                            | "sich"
                    ) || b.is(de::VERB | de::PART | de::ADJ) && b.is(LOW))
            }
            "ob" => {
                clause(i + 1)
                    && matches!(
                        before,
                        "weiss"
                            | "weiß"
                            | "frage"
                            | "fragt"
                            | "fragte"
                            | "wissen"
                            | "mich"
                            | "sich"
                    )
                    && !joined
            }
            "wenn" => {
                !joined
                    && clause(i + 1)
                    && (b.is(de::VERB | de::PART) || matches!(before, "mich" | "dich" | "uns"))
                    && b.is(LOW)
            }
            _ => false,
        };
        if missing {
            hit(
                out,
                "de.comma",
                b.range().start..t.range().end,
                [format!("{}, {}", s.word(i - 1), s.word(i))],
            );
        }
    }
}
