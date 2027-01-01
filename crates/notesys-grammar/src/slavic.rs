//! General agreement and orthography checks for Polish and Russian,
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
        Lang::Pl => polish(s, out),
        Lang::Ru => russian(s, out),
        _ => {}
    }
}

// ---- Polish ----

fn polish(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Past-tense gender/person agreement after pronouns ("Ona poszłem" -> "poszła").
        if i + 1 < n && s.has(i + 1, WORD) && !s.has(i + 1, CAP | ODD | TIGHT) {
            let v = s.low(i + 1);
            // Present 3sg vs 3pl: "On czytają" -> "czyta".
            if matches!(w, "on" | "ona" | "ono")
                && v.len() >= 5
                && let Some(stem) = v.strip_suffix("ją")
                && knows(Lang::Pl, stem)
            {
                hit(
                    out,
                    "pl.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, stem.into())],
                );
                continue;
            }
            // Past tense stem + wrong suffix (-łem/-łam/-łeś/-łaś/-ł/-ła/-ło/-li/-ły).
            let suffix = [
                "łem", "łam", "łeś", "łaś", "liśmy", "łyśmy", "liście", "łyście", "ło", "ła", "li",
                "ły", "ł",
            ]
            .into_iter()
            .find(|sfx| v.ends_with(sfx) && v.len() > sfx.len() + 2);
            if let Some(sfx) = suffix {
                let stem = &v[..v.len() - sfx.len()];
                let target_sfx = match w {
                    "ona" if sfx != "ła" => Some("ła"),
                    "on" if sfx != "ł" => Some("ł"),
                    "ono" if sfx != "ło" => Some("ło"),
                    "oni" if sfx != "li" => Some("li"),
                    "one" if sfx != "ły" => Some("ły"),
                    _ => None,
                };
                if let Some(ts) = target_sfx {
                    let cand = format!("{stem}{ts}");
                    if knows(Lang::Pl, &cand) {
                        hit(
                            out,
                            "pl.agreement",
                            s.list[i + 1].range(),
                            [cased(s, i + 1, cand)],
                        );
                        continue;
                    }
                }
            }
        }

        // Plural animate/common subject + 3sg verb: "Dzieci bawi się" -> "bawią się".
        if matches!(
            w,
            "dzieci"
                | "ludzie"
                | "rodzice"
                | "oni"
                | "one"
                | "studenci"
                | "uczniowie"
                | "kobiety"
                | "mężczyźni"
        ) && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
        {
            let v = s.low(i + 1);
            if v.len() >= 4 {
                let pl_cands: [Option<String>; 3] = [
                    v.strip_suffix('i').map(|st| format!("{st}ią")),
                    v.strip_suffix('y').map(|st| format!("{st}ą")),
                    Some(format!("{v}ją")),
                ];
                if let Some(pl) = pl_cands.into_iter().flatten().find(|c| knows(Lang::Pl, c)) {
                    hit(
                        out,
                        "pl.agreement",
                        s.list[i + 1].range(),
                        [cased(s, i + 1, pl)],
                    );
                }
            }
        }

        // Adjective-noun feminine accusative agreement: "piękny dziewczynę" -> "piękną dziewczynę".
        if i + 1 < n
            && s.has(i, WORD)
            && !s.has(i, CAP | ODD)
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
        {
            let adj = w;
            let noun = s.low(i + 1);
            if adj.len() >= 4
                && noun.len() >= 4
                && noun.ends_with('ę')
                && !matches!(
                    noun,
                    "się"
                        | "mogę"
                        | "chcę"
                        | "idę"
                        | "widzę"
                        | "lubię"
                        | "robię"
                        | "wiem"
                        | "muszę"
                        | "piszę"
                        | "czytam"
                        | "żyję"
                        | "będę"
                        | "trochę"
                        | "proszę"
                )
                && (adj.ends_with('y') || adj.ends_with('i'))
                && !matches!(
                    adj,
                    "czy"
                        | "gdy"
                        | "aby"
                        | "żeby"
                        | "który"
                        | "albo"
                        | "czyli"
                        | "między"
                        | "przy"
                        | "ani"
                        | "jeszcze"
                        | "nawet"
                        | "tylko"
                        | "gdyby"
                        | "oby"
                        | "niby"
                        | "zwykle"
                        | "wtedy"
                        | "nigdy"
                        | "kiedy"
                        | "wszyscy"
                        | "mieli"
                        | "byli"
                        | "dali"
                        | "niech"
                        | "jakby"
                        | "ponieważ"
                        | "gdzie"
                        | "tutaj"
                        | "może"
                )
            {
                let stem_end = adj.len() - 1;
                let fem_acc = if (adj.ends_with('i')
                    && adj.len() >= 5
                    && !adj.ends_with("ki")
                    && !adj.ends_with("gi"))
                    || adj.ends_with('y')
                {
                    format!("{}ą", &adj[..stem_end])
                } else {
                    format!("{adj}ą")
                };
                if knows(Lang::Pl, &fem_acc) && knows(Lang::Pl, noun) {
                    hit(
                        out,
                        "pl.agreement",
                        s.list[i].range(),
                        [cased(s, i, fem_acc)],
                    );
                }
            }
        }
    }
}

// ---- Russian ----

fn ru_verb_match(pron: &str, v: &str) -> Option<String> {
    // Past tense: -л / -ла / -ло / -ли.
    for sfx in ["ла", "ло", "ли", "л"] {
        if let Some(stem) = v.strip_suffix(sfx)
            && stem.chars().count() >= 2
        {
            let target = match pron {
                "он" if sfx != "л" => Some("л"),
                "она" if sfx != "ла" => Some("ла"),
                "оно" if sfx != "ло" => Some("ло"),
                "мы" | "вы" | "они" if sfx != "ли" => Some("ли"),
                _ => None,
            };
            if let Some(ts) = target {
                let cand = format!("{stem}{ts}");
                if knows(Lang::Ru, &cand) {
                    return Some(cand);
                }
            }
            return None;
        }
    }
    // Present tense common ending fixes validated by the dictionary.
    let pairs: &[(&str, &str)] = match pron {
        "я" => &[
            ("ешь", "у"),
            ("ет", "у"),
            ("ем", "у"),
            ("ете", "у"),
            ("ут", "у"),
            ("ёшь", "у"),
            ("ёт", "у"),
            ("ём", "у"),
            ("ёте", "у"),
            ("ют", "ю"),
            ("ишь", "ю"),
            ("ит", "ю"),
            ("им", "ю"),
            ("ите", "ю"),
            ("ят", "ю"),
        ],
        "ты" => &[
            ("ет", "ешь"),
            ("ем", "ешь"),
            ("ете", "ешь"),
            ("ут", "ешь"),
            ("ёт", "ёшь"),
            ("ём", "ёшь"),
            ("ёте", "ёшь"),
            ("ют", "ешь"),
            ("ит", "ишь"),
            ("им", "ишь"),
            ("ите", "ишь"),
            ("ят", "ишь"),
        ],
        "он" | "она" | "оно" => &[
            ("ешь", "ет"),
            ("ем", "ет"),
            ("ете", "ет"),
            ("ут", "ет"),
            ("ют", "ет"),
            ("ёшь", "ёт"),
            ("ём", "ёт"),
            ("ёте", "ёт"),
            ("ишь", "ит"),
            ("им", "ит"),
            ("ите", "ит"),
            ("ят", "ит"),
            ("ат", "ит"),
            ("ишь", "ет"),
            ("ите", "ете"),
        ],
        "мы" => &[
            ("ешь", "ем"),
            ("ет", "ем"),
            ("ете", "ем"),
            ("ут", "ем"),
            ("ют", "ем"),
            ("ёшь", "ём"),
            ("ёт", "ём"),
            ("ёте", "ём"),
            ("ишь", "им"),
            ("ит", "им"),
            ("ите", "им"),
            ("ят", "им"),
            ("ат", "им"),
        ],
        "вы" => &[
            ("ешь", "ете"),
            ("ет", "ете"),
            ("ем", "ете"),
            ("ут", "ете"),
            ("ют", "ете"),
            ("ёшь", "ёте"),
            ("ёт", "ёте"),
            ("ём", "ёте"),
            ("ишь", "ите"),
            ("ит", "ите"),
            ("им", "ите"),
            ("ят", "ите"),
            ("ат", "ите"),
        ],
        "они" => &[
            ("ет", "ют"),
            ("ет", "ут"),
            ("ешь", "ют"),
            ("ешь", "ут"),
            ("ем", "ют"),
            ("ем", "ут"),
            ("ете", "ют"),
            ("ете", "ут"),
            ("ёт", "ют"),
            ("ёт", "ут"),
            ("ёшь", "ют"),
            ("ит", "ят"),
            ("ит", "ат"),
            ("ишь", "ят"),
            ("им", "ят"),
            ("ите", "ят"),
        ],
        _ => return None,
    };
    for &(from, to) in pairs {
        if let Some(stem) = v.strip_suffix(from)
            && stem.chars().count() >= 2
        {
            let cand = format!("{stem}{to}");
            if knows(Lang::Ru, &cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn russian(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Spelling rule: жи/ши, ча/ща, чу/щу.
        if w.contains("жы")
            || w.contains("шы")
            || w.contains("чя")
            || w.contains("щя")
            || w.contains("чю")
            || w.contains("щю")
        {
            let fixed = w
                .replace("жы", "жи")
                .replace("шы", "ши")
                .replace("чя", "ча")
                .replace("щя", "ща")
                .replace("чю", "чу")
                .replace("щю", "щу");
            if fixed != w && knows(Lang::Ru, &fixed) {
                hit(
                    out,
                    "ru.orthography",
                    s.list[i].range(),
                    [cased(s, i, fixed)],
                );
            }
        }

        // Pronoun + verb agreement.
        if matches!(w, "я" | "ты" | "он" | "она" | "оно" | "мы" | "вы" | "они")
            && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
        {
            let v = s.low(i + 1);
            if v.chars().count() >= 4
                && let Some(repl) = ru_verb_match(w, v)
            {
                hit(
                    out,
                    "ru.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, repl)],
                );
            }
        }

        // Adjective-noun nominative gender/number agreement: "новая дом" -> "новый дом", "большой книга" -> "большая книга".
        if i + 1 < n
            && s.has(i, WORD)
            && !s.has(i, CAP | ODD)
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && !matches!(
                i.checked_sub(1).map(|p| s.low(p)),
                Some(
                    "в" | "на"
                        | "о"
                        | "об"
                        | "по"
                        | "к"
                        | "с"
                        | "со"
                        | "от"
                        | "из"
                        | "до"
                        | "у"
                        | "за"
                        | "под"
                        | "над"
                        | "для"
                        | "без"
                        | "при"
                        | "про"
                        | "через"
                )
            )
        {
            let adj = w;
            let noun = s.low(i + 1);
            if adj.chars().count() >= 5 && noun.chars().count() >= 3 && knows(Lang::Ru, noun) {
                let adj_stem = ["ый", "ий", "ой", "ая", "яя", "ое", "ее"]
                    .into_iter()
                    .find_map(|sfx| adj.strip_suffix(sfx).map(|st| (st, sfx)));
                if let Some((st, sfx)) = adj_stem {
                    let masc_adj = matches!(sfx, "ый" | "ий" | "ой");
                    let fem_adj = matches!(sfx, "ая" | "яя");
                    let neut_adj = matches!(sfx, "ое" | "ее");
                    let noun_fem = (noun.ends_with('а') || noun.ends_with('я'))
                        && !matches!(
                            noun,
                            "папа" | "дедушка" | "дядя" | "мужчина" | "юноша" | "коллега"
                        );
                    let noun_neut =
                        noun.ends_with('о') || noun.ends_with('е') || noun.ends_with("мя");
                    let noun_masc = !noun_fem
                        && !noun_neut
                        && !noun.ends_with(['ы', 'и', 'ь'])
                        && !matches!(noun, "кофе" | "такси" | "метро" | "кино");
                    // Only check clear unambiguous endings at nominative positions.
                    let cand = if noun_fem && (masc_adj || neut_adj) {
                        Some(format!("{st}ая"))
                    } else if noun_neut && (masc_adj || fem_adj) {
                        Some(format!("{st}ое"))
                    } else if noun_masc && (fem_adj || neut_adj) {
                        Some(format!("{st}ый"))
                    } else {
                        None
                    };
                    if let Some(repl) = cand
                        && knows(Lang::Ru, &repl)
                    {
                        hit(out, "ru.agreement", s.list[i].range(), [cased(s, i, repl)]);
                    }
                }
            }
        }
    }
}
