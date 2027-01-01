//! Makes `data/harper/en.lex` and `data/harper/en_irregular.txt` from the dictionary of Harper
//! (Apache-2.0). Run it with the path of its `harper-core` folder:
//! `cargo run --release --example build_en_lexicon -- <harper-core>`

use notesys_grammar::lexicon::{self, en};
use std::collections::BTreeMap;

fn ends(w: &str, s: &[&str]) -> bool {
    s.iter().any(|s| w.ends_with(s))
}

/// Before "y", is there a consonant? Then it changes to "i".
fn y_changes(w: &str) -> bool {
    w.ends_with('y') && w.chars().rev().nth(1).is_some_and(|c| !"aeiou".contains(c))
}

fn add(w: &str, e: &str, plain_e: bool) -> String {
    if y_changes(w) && !e.starts_with('i') {
        format!("{}i{e}", &w[..w.len() - 1])
    } else if plain_e && w.ends_with('e') {
        format!("{}{e}", &w[..w.len() - 1])
    } else {
        format!("{w}{e}")
    }
}

fn main() {
    let from = std::env::args().nth(1).expect("the harper-core folder");
    let text = std::fs::read_to_string(format!("{from}/dictionary.dict")).unwrap();
    let mut words: BTreeMap<String, u32> = BTreeMap::new();
    let mut put = |w: String, t: u32| {
        if w.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
            *words.entry(w).or_default() |= t;
        }
    };
    for line in text.lines() {
        let line = line.split('#').next().unwrap().trim();
        let Some((word, flags)) = line.split_once('/') else {
            continue;
        };
        let has = |c: char| flags.contains(c);
        // Names, short forms and swear words are left out: they count as unknown.
        if has('O') || has('4') || has('x') || has('†') || word.starts_with(char::is_uppercase) {
            continue;
        }
        let mut t = 0;
        if has('N') || has('9') {
            t |= if has('9') && !has('0') {
                en::NPL
            } else {
                en::NSG
            };
            if has('9') && has('0') {
                t |= en::NPL;
            }
            if has('m') || has('w') {
                t |= en::MASS;
            }
        }
        if has('V') {
            if has('t') {
                t |= en::VBD
            }
            if has('T') {
                t |= en::VBN
            }
            if has('j') {
                t |= en::VBD | en::VBN
            }
            if has('6') {
                t |= en::VBG
            }
            if has('h') {
                t |= en::VBZ
            }
            if !"tTj6h".chars().any(has) || "dGSb".chars().any(has) {
                t |= en::VB
            }
        }
        for (c, bit) in [
            ('J', en::JJ),
            ('R', en::RB),
            ('P', en::PREP),
            ('D', en::DET),
            ('q', en::DET),
            ('I', en::PRON),
            ('C', en::CONJ),
            ('c', en::JJR),
            ('u', en::JJS),
        ] {
            if has(c) {
                t |= bit
            }
        }
        put(word.to_owned(), t);
        let prefixes: Vec<&str> = [
            ('U', "un"),
            ('r', "re"),
            ('i', "in"),
            ('E', "dis"),
            ('e', "de"),
        ]
        .iter()
        .filter(|p| has(p.0))
        .map(|p| p.1)
        .collect();
        let mut forms = vec![(word.to_owned(), t)];
        let verb = has('V');
        if has('S') {
            let form = if y_changes(word) {
                add(word, "es", false)
            } else if ends(word, &["s", "x", "z", "h"]) {
                format!("{word}es")
            } else {
                format!("{word}s")
            };
            let form = form.replace("yies", "ies");
            forms.push((
                form,
                if has('N') { en::NPL } else { 0 } | if verb { en::VBZ } else { 0 },
            ));
        }
        if has('d') {
            let form = if word.ends_with('e') {
                format!("{word}d")
            } else {
                add(word, "ed", false)
            };
            forms.push((form, en::VBD | en::VBN));
        }
        if has('G') {
            forms.push((add(word, "ing", true), en::VBG));
        }
        for (f, bit) in forms {
            for p in &prefixes {
                put(format!("{p}{f}"), bit);
            }
            put(f, bit);
        }
        if has('Y') {
            let form = if word.ends_with("le") {
                format!("{}y", &word[..word.len() - 1])
            } else {
                add(word, "ly", false)
            };
            put(form, en::RB);
        }
        if has('>') {
            let form = if word.ends_with('e') {
                format!("{word}r")
            } else {
                add(word, "er", false)
            };
            put(
                form,
                if has('J') { en::JJR } else { 0 } | if has('N') || verb { en::NSG } else { 0 },
            );
        }
        if has('Z') {
            put(
                if word.ends_with('e') {
                    format!("{word}rs")
                } else {
                    add(word, "ers", false)
                },
                en::NPL,
            );
        }
        if has('^') {
            put(
                if word.ends_with('e') {
                    format!("{word}st")
                } else {
                    add(word, "est", false)
                },
                en::JJS,
            );
        }
        if has('n') {
            put(
                if word.ends_with('e') {
                    add(word, "ion", true)
                } else if y_changes(word) {
                    format!("{}ication", &word[..word.len() - 1])
                } else {
                    format!("{word}en")
                },
                en::NSG,
            );
        }
        if has('X') {
            put(
                if word.ends_with('e') {
                    add(word, "ions", true)
                } else if y_changes(word) {
                    format!("{}ications", &word[..word.len() - 1])
                } else {
                    format!("{word}ens")
                },
                en::NPL,
            );
        }
        if has('z') {
            put(add(word, "ings", true), en::NPL);
        }
        if has('p') {
            put(add(word, "ness", false), en::NSG | en::MASS);
        }
        if has('L') {
            put(format!("{word}ment"), en::NSG);
        }
        if has('v') {
            put(add(word, "ive", true), en::JJ);
        }
        if has('B') {
            put(add(word, "able", !word.ends_with("ee")), en::JJ);
        }
        if has('f') {
            put(format!("{word}ful"), en::JJ);
        }
    }
    // ["go", "went", "gone"], one entry on a line.
    let mut out = String::new();
    for (file, key) in [("irregular_verbs.json", 'v'), ("irregular_nouns.json", 'n')] {
        for line in std::fs::read_to_string(format!("{from}/{file}"))
            .unwrap()
            .lines()
        {
            let line = line.trim();
            if line.starts_with("[\"") {
                let parts: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
                out.push_str(&format!("{key} {}\n", parts.join(" ")));
                // The irregular tables can name words with no explicit noun/verb flag in
                // dictionary.dict (for example "children"). Their forms are authoritative.
                let inflections: Vec<(&str, u32)> = match (key, parts.as_slice()) {
                    ('n', [base, plural]) => vec![(*base, en::NSG), (*plural, en::NPL)],
                    ('v', [base, past, participle]) => {
                        vec![(*base, en::VB), (*past, en::VBD), (*participle, en::VBN)]
                    }
                    _ => Vec::new(),
                };
                for (word, tag) in inflections {
                    if word.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                        *words.entry(word.to_owned()).or_default() |= tag;
                    }
                }
            }
        }
    }
    std::fs::write("data/harper/en_irregular.txt", out).unwrap();
    words.retain(|w, t| *t != 0 && w.len() < 24);
    let bytes = lexicon::pack_table(&words);
    std::fs::write("data/harper/en.lex", &bytes).unwrap();
    println!("{} words, {} bytes", words.len(), bytes.len());
}
