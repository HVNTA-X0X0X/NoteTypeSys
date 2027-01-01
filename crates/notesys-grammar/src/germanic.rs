//! General agreement and orthography checks for Dutch and Afrikaans,
//! validated against each language's packed dictionary (`spell::knows`).

use crate::Lang;
use crate::checks::hit;
use crate::lexicon::upper_first;
use crate::pack::{Hit, Sentence};
use crate::spell::knows;
use crate::token::class::*;

fn cased(s: &Sentence<'_>, i: usize, repl: String) -> String {
    if s.has(i, CAP) {
        upper_first(&repl)
    } else {
        repl
    }
}

pub fn check(lang: Lang, s: &Sentence<'_>, out: &mut Vec<Hit>) {
    match lang {
        Lang::Nl => dutch(s, out),
        Lang::Af => afrikaans(s, out),
        _ => {}
    }
}

fn dutch_plural_verb(v: &str) -> Option<String> {
    let fixed = match v {
        "heb" | "hebt" | "heeft" => return Some("hebben".into()),
        "ben" | "bent" | "is" => return Some("zijn".into()),
        "kan" | "kunt" => return Some("kunnen".into()),
        "wil" | "wilt" => return Some("willen".into()),
        "zal" | "zult" => return Some("zullen".into()),
        "mag" => return Some("mogen".into()),
        "moet" => return Some("moeten".into()),
        "doe" | "doet" => return Some("doen".into()),
        "ga" | "gaat" => return Some("gaan".into()),
        "sta" | "staat" => return Some("staan".into()),
        "zie" | "ziet" => return Some("zien".into()),
        "kom" | "komt" => return Some("komen".into()),
        "was" => return Some("waren".into()),
        _ => None,
    };
    if fixed.is_some() {
        return fixed;
    }
    let stem = v.strip_suffix('t')?;
    if stem.len() < 3 {
        return None;
    }
    // Try direct +en (speelt -> spelen via open syllable) or stem+en.
    let direct = format!("{stem}en");
    if knows(Lang::Nl, &direct) {
        return Some(direct);
    }
    // Handle doubled vowel reduction: speelt -> spelen, maakt -> maken, loopt -> lopen.
    let chars: Vec<char> = stem.chars().collect();
    let n = chars.len();
    if n >= 4
        && chars[n - 2] == chars[n - 3]
        && matches!(chars[n - 2], 'a' | 'e' | 'o' | 'u')
        && !matches!(chars[n - 1], 'a' | 'e' | 'i' | 'o' | 'u')
    {
        let mut open = String::with_capacity(stem.len() + 2);
        for &c in &chars[..n - 2] {
            open.push(c);
        }
        open.push(chars[n - 1]);
        open.push_str("en");
        if knows(Lang::Nl, &open) {
            return Some(open);
        }
    }
    None
}

fn dutch(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Modal "wil" never takes -t in 3sg ("hij wilt" -> "hij wil").
        if matches!(w, "hij" | "zij" | "ze" | "het" | "men" | "er")
            && i + 1 < n
            && s.low(i + 1) == "wilt"
        {
            hit(
                out,
                "nl.agreement",
                s.list[i + 1].range(),
                [cased(s, i + 1, "wil".into())],
            );
        }
        // Plural pronoun + singular finite verb: "Wij heb een nieuwe fiets." -> "hebben".
        if matches!(w, "wij" | "we" | "jullie")
            && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
        {
            let v = s.low(i + 1);
            if matches!(
                v,
                "heb"
                    | "hebt"
                    | "heeft"
                    | "ben"
                    | "bent"
                    | "is"
                    | "kan"
                    | "wil"
                    | "zal"
                    | "mag"
                    | "moet"
                    | "was"
                    | "doe"
                    | "doet"
                    | "ga"
                    | "gaat"
                    | "sta"
                    | "staat"
                    | "zie"
                    | "ziet"
                    | "kom"
                    | "komt"
            ) && let Some(pl) = dutch_plural_verb(v)
            {
                hit(
                    out,
                    "nl.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, pl)],
                );
            }
        }
        // Plural noun phrase: "De kinderen speelt in de tuin." -> "spelen".
        if matches!(
            w,
            "de" | "deze"
                | "die"
                | "onze"
                | "hun"
                | "haar"
                | "alle"
                | "veel"
                | "vele"
                | "twee"
                | "drie"
                | "sommige"
        ) && i + 2 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.has(i + 2, WORD)
            && !s.has(i + 2, CAP | ODD)
        {
            let noun = s.low(i + 1);
            let v = s.low(i + 2);
            // Clear Dutch plural nouns end in -eren or -en (excluding common singular words like "tijden"/"reden"/"leven").
            let is_pl_noun = noun.ends_with("eren")
                || (noun.len() >= 6
                    && noun.ends_with("en")
                    && !matches!(
                        noun,
                        "leven"
                            | "reden"
                            | "teken"
                            | "regen"
                            | "zomer"
                            | "keuken"
                            | "toren"
                            | "molen"
                            | "deken"
                            | "laken"
                            | "baken"
                            | "oven"
                            | "open"
                            | "boven"
                            | "tussen"
                            | "binnen"
                            | "buiten"
                            | "morgen"
                            | "eigen"
                            | "samen"
                            | "tegen"
                            | "wegen"
                            | "zegen"
                            | "heden"
                            | "zuiden"
                            | "noorden"
                            | "oosten"
                            | "westen"
                            | "midden"
                            | "beiden"
                            | "allen"
                            | "mensen"
                    ));
            let verb_skip = matches!(
                v,
                "met"
                    | "niet"
                    | "wat"
                    | "dat"
                    | "het"
                    | "tot"
                    | "uit"
                    | "want"
                    | "groet"
                    | "straat"
                    | "tijd"
                    | "kant"
                    | "part"
                    | "hart"
                    | "feest"
                    | "lijst"
                    | "dienst"
                    | "kunst"
                    | "markt"
                    | "soort"
                    | "buurt"
                    | "beurt"
                    | "start"
                    | "gast"
                    | "kast"
                    | "last"
                    | "post"
                    | "rest"
                    | "test"
                    | "tekst"
                    | "recht"
                    | "licht"
                    | "nacht"
                    | "lucht"
                    | "vlucht"
                    | "kracht"
                    | "macht"
                    | "gedacht"
                    | "bericht"
                    | "gezicht"
                    | "gewicht"
                    | "moment"
                    | "punt"
                    | "rent"
                    | "sport"
                    | "kort"
                    | "groot"
                    | "zwart"
                    | "breed"
                    | "oud"
                    | "vast"
                    | "laat"
                    | "echt"
                    | "fijn"
                    | "goed"
            );
            if is_pl_noun
                && !verb_skip
                && v.ends_with('t')
                && v.len() >= 5
                && let Some(pl) = dutch_plural_verb(v)
            {
                hit(
                    out,
                    "nl.agreement",
                    s.list[i + 2].range(),
                    [cased(s, i + 2, pl)],
                );
            }
        }
    }
}

fn afrikaans(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Common circumflex orthography (always wrong without circumflex in standard Afrikaans).
        let circumflex = match w {
            "wereld" => Some("wêreld"),
            "more" => None, // "more" can be English; handled carefully below.
            _ => None,
        };
        if let Some(repl) = circumflex {
            hit(
                out,
                "af.agreement",
                s.list[i].range(),
                [cased(s, i, repl.into())],
            );
        }
        // "het" + missing ge- prefix on common Afrikaans past participles at end of clause.
        if w == "het"
            && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
            && s.list.get(i + 2).is_none_or(|t| t.is(PUNCT))
        {
            let v = s.low(i + 1);
            if v.len() >= 4
                && !v.starts_with("ge")
                && !v.starts_with("be")
                && !v.starts_with("ver")
                && !v.starts_with("ont")
                && !v.starts_with("her")
                && !v.starts_with("mis")
                && !matches!(
                    v,
                    "nie"
                        | "dit"
                        | "dat"
                        | "hom"
                        | "haar"
                        | "ons"
                        | "hulle"
                        | "my"
                        | "jou"
                        | "sy"
                        | "een"
                        | "twee"
                        | "baie"
                        | "min"
                        | "meer"
                        | "goed"
                        | "groot"
                        | "klein"
                        | "nuut"
                        | "geld"
                        | "tyd"
                        | "huis"
                        | "werk"
                        | "kos"
                        | "water"
                        | "boek"
                        | "boeke"
                        | "kind"
                        | "kinders"
                        | "hond"
                        | "kat"
                        | "motor"
                        | "vriend"
                        | "vriende"
                        | "man"
                        | "vrou"
                        | "naam"
                        | "plek"
                        | "dag"
                        | "nag"
                        | "jaar"
                        | "hand"
                        | "hart"
                        | "kop"
                        | "oog"
                        | "oë"
                        | "stem"
                        | "rede"
                        | "plan"
                        | "idea"
                        | "idee"
                        | "probleem"
                        | "vraag"
                        | "antwoord"
                        | "nuus"
                        | "liefde"
                        | "vrede"
                        | "hoop"
                        | "krag"
                        | "mag"
                        | "reg"
                        | "kans"
                        | "keuse"
                        | "foute"
                        | "fout"
                        | "ding"
                        | "dinge"
                        | "sin"
                        | "sinn"
                        | "lus"
                        | "honger"
                        | "dors"
                        | "slaap"
                        | "rus"
                        | "pyn"
                        | "skuld"
                        | "twyfel"
                        | "vrees"
                        | "angs"
                        | "moed"
                        | "geduld"
                        | "geluk"
                        | "sukses"
                        | "beheer"
                        | "toegang"
                        | "ondervinding"
                        | "kennis"
                        | "belang"
                        | "respek"
                        | "vertroue"
                        | "steun"
                        | "hulp"
                        | "waarde"
                        | "betekenis"
                        | "effek"
                        | "invloed"
                        | "gevolg"
                        | "oord"
                        | "rol"
                        | "doel"
                        | "taak"
                        | "les"
                        | "klas"
                        | "toets"
                        | "eksamen"
                        | "tussen"
                        | "al"
                        | "reeds"
                        | "nou"
                        | "hier"
                        | "daar"
                        | "ook"
                        | "self"
                        | "nog"
                        | "eers"
                        | "wel"
                        | "tog"
                        | "maar"
                        | "want"
                        | "dus"
                        | "net"
                        | "slegs"
                        | "selfs"
                        | "bietjie"
                        | "genoeg"
                        | "gehad"
                        | "gewees"
                        | "gegaan"
                        | "gekom"
                        | "gesien"
                        | "gedoen"
                        | "gegee"
                        | "geskryf"
                        | "gelees"
                        | "gekoop"
                        | "verkoop"
                        | "gespeel"
                        | "gewerk"
                        | "gehelp"
                        | "gepraat"
                        | "geluister"
                        | "gewag"
                        | "gekyk"
                        | "gehoor"
                        | "gedink"
                        | "geweet"
                        | "gebly"
                        | "geslaap"
                        | "geëet"
                        | "gedrink"
                        | "gehardloop"
                        | "geloop"
                        | "gevat"
                        | "gestuur"
                        | "gebring"
                        | "gevra"
                        | "gesê"
                )
            {
                let ge = format!("ge{v}");
                if knows(Lang::Af, &ge) {
                    hit(
                        out,
                        "af.agreement",
                        s.list[i + 1].range(),
                        [cased(s, i + 1, ge)],
                    );
                }
            }
        }
        // Subject + "was" + clause-final intransitive past participle -> "het"
        // (Afrikaans forms the active past tense with "het", never "was").
        if matches!(w, "ek" | "jy" | "hy" | "sy" | "ons" | "julle" | "hulle")
            && i + 2 < n
            && s.low(i + 1) == "was"
        {
            let mut end_idx = None;
            for j in (i + 2)..n {
                if !s.has(j, WORD) || matches!(s.low(j), "en" | "maar" | "want" | "dat" | "omdat") {
                    break;
                }
                end_idx = Some(j);
            }
            if let Some(j) = end_idx
                && matches!(
                    s.low(j),
                    "gegaan"
                        | "gekom"
                        | "gebly"
                        | "geloop"
                        | "gehardloop"
                        | "geval"
                        | "geslaap"
                        | "gewerk"
                        | "gesit"
                        | "gestaan"
                        | "gewees"
                )
            {
                hit(
                    out,
                    "af.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, "het".into())],
                );
            }
        }
    }
}
