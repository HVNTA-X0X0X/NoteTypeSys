//! Precision-first multilingual spellchecking and diacritic restoration.
//!
//! Uses zlib-packed frequency wordlists (`data/words/<lang>.txt`) unpacked lazily per language.
//! Zero allocations on known words; stack-allocated Unicode Damerau-Levenshtein on unknown tokens.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::sync::OnceLock;

use crate::Lang;
use crate::checks::hit;
use crate::lexicon::upper_first;
use crate::pack::{Hit, Pack, Sentence};
use crate::token::class::*;

const MAX_WORD_CHARS: usize = 36;

struct WordList {
    known: HashSet<&'static str>,
    candidates: Vec<&'static str>,
    /// Candidate indices grouped by diacritic-folded first character.
    by_first: HashMap<char, Vec<u32>>,
    /// Candidate indices grouped by full diacritic-folded form (Latin languages).
    by_folded: HashMap<String, Vec<u32>>,
}

fn list(lang: Lang) -> &'static WordList {
    static LISTS: [OnceLock<WordList>; Lang::ALL.len()] =
        [const { OnceLock::new() }; Lang::ALL.len()];
    LISTS[lang as usize].get_or_init(|| {
        let mut raw = String::new();
        let packed = lang.words_packed();
        if !packed.is_empty() {
            flate2::read::ZlibDecoder::new(packed)
                .read_to_string(&mut raw)
                .expect("packed wordlist is valid");
        }
        let text: &'static str = raw.leak();
        let mut known = HashSet::new();
        let mut candidates = Vec::new();
        let mut by_first: HashMap<char, Vec<u32>> = HashMap::new();
        let mut by_folded: HashMap<String, Vec<u32>> = HashMap::new();
        let fold_latin = matches!(
            lang,
            Lang::De
                | Lang::Fr
                | Lang::Es
                | Lang::It
                | Lang::Pt
                | Lang::Nl
                | Lang::Af
                | Lang::Pl
                | Lang::Tr
        );
        let mut in_known_only = false;
        for line in text.lines() {
            let w = line.trim();
            if w.is_empty() {
                continue;
            }
            if w == "---" {
                in_known_only = true;
                continue;
            }
            known.insert(w);
            if !in_known_only && let Ok(idx) = u32::try_from(candidates.len()) {
                candidates.push(w);
                if let Some(first) = w.chars().next() {
                    let key = if fold_latin { fold_char(first) } else { first };
                    by_first.entry(key).or_default().push(idx);
                }
                if fold_latin {
                    let folded = fold_str(w);
                    if folded != w {
                        by_folded.entry(folded).or_default().push(idx);
                    }
                }
            }
        }
        WordList {
            known,
            candidates,
            by_first,
            by_folded,
        }
    })
}

/// Whether `low` is in the language's packed frequency/common dictionary.
pub fn knows(lang: Lang, low: &str) -> bool {
    !low.is_empty() && list(lang).known.contains(low)
}

/// Fold common Latin diacritics to their plain ASCII base letter for indexing and lookup.
pub fn fold_char(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
        'ś' | 'ş' | 'š' => 's',
        'ť' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

pub fn fold_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.push(fold_char(c));
    }
    out
}

fn is_compound(wl: &WordList, low: &str, links: &[&str]) -> bool {
    let len = low.len();
    if len < 8 {
        return false;
    }
    for (i, _) in low.char_indices() {
        if i < 4 || len - i < 4 {
            continue;
        }
        let left = &low[..i];
        if !wl.known.contains(left) {
            continue;
        }
        let rest = &low[i..];
        if wl.known.contains(rest) {
            return true;
        }
        for link in links {
            if let Some(right) = rest.strip_prefix(link)
                && right.len() >= 4
                && wl.known.contains(right)
            {
                return true;
            }
        }
    }
    false
}

fn is_en_inflection(low: &str, known: impl Fn(&str) -> bool) -> bool {
    if ["s", "es", "d", "ed", "r", "er", "ing", "ly"]
        .iter()
        .any(|sfx| low.strip_suffix(sfx).is_some_and(&known))
    {
        return true;
    }
    if ["ies", "ied"]
        .iter()
        .any(|s| low.strip_suffix(s).is_some_and(|b| known(&format!("{b}y"))))
    {
        return true;
    }
    ["ed", "ing", "er"].iter().any(|sfx| {
        low.strip_suffix(sfx).is_some_and(|stem| {
            let b = stem.as_bytes();
            let doubled = b.len() > 1 && b[b.len() - 1] == b[b.len() - 2];
            (doubled && known(&stem[..stem.len() - 1])) || known(&format!("{stem}e"))
        })
    })
}

/// Accept Tamil hard-consonant sandhi doubling (`vallinam migum`: க்/ச்/த்/ப்)
/// before a following word beginning with the same consonant when the bare stem is known.
fn is_tamil_sandhi(wl: &WordList, low: &str, s: &Sentence<'_>, i: usize) -> bool {
    let Some(next) = s.list.get(i + 1).filter(|t| t.is(WORD)) else {
        return false;
    };
    let Some(next_first) = s.tokens.low(next).chars().next() else {
        return false;
    };
    for (sfx, init) in [("க்", 'க'), ("ச்", 'ச'), ("த்", 'த'), ("ப்", 'ப')]
    {
        if next_first == init
            && let Some(base) = low.strip_suffix(sfx)
            && !base.is_empty()
            && wl.known.contains(base)
        {
            return true;
        }
    }
    false
}

/// Stack-only Unicode Damerau-Levenshtein distance for words up to `MAX_WORD_CHARS - 1` chars.
fn damerau_chars(a: &[char], b: &[char], max_dist: usize) -> usize {
    let (m, n) = (a.len(), b.len());
    if m.abs_diff(n) > max_dist || m >= MAX_WORD_CHARS || n >= MAX_WORD_CHARS {
        return max_dist + 1;
    }
    let mut prev2 = [0u8; MAX_WORD_CHARS];
    let mut prev1 = [0u8; MAX_WORD_CHARS];
    let mut curr = [0u8; MAX_WORD_CHARS];
    for (j, cell) in prev1.iter_mut().enumerate().take(n + 1) {
        *cell = j as u8;
    }
    for i in 1..=m {
        curr[0] = i as u8;
        let mut row_min = curr[0];
        for j in 1..=n {
            let cost = u8::from(a[i - 1] != b[j - 1]);
            let mut d = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(prev2[j - 2] + 1);
            }
            curr[j] = d;
            row_min = row_min.min(d);
        }
        if usize::from(row_min) > max_dist {
            return max_dist + 1;
        }
        prev2[..=n].copy_from_slice(&prev1[..=n]);
        prev1[..=n].copy_from_slice(&curr[..=n]);
    }
    usize::from(prev1[n])
}

/// Compare whether two words contain the same multiset/set of characters (catches transpositions & doubled letters).
fn same_char_bag(a: &[char], b: &[char]) -> bool {
    a.iter().all(|c| b.contains(c)) && b.iter().all(|c| a.contains(c))
}

fn known_short_swap(lang: Lang, low: &str, wl: &WordList) -> Option<&'static str> {
    let pairs: &[(&str, &str)] = match lang {
        Lang::Pl => &[("u", "ó"), ("ó", "u"), ("ż", "rz"), ("rz", "ż")],
        Lang::Ar | Lang::Ur => &[("ه", "ة"), ("ة", "ه"), ("ي", "ى"), ("ى", "ي")],
        _ => return None,
    };
    let mut found: Option<&'static str> = None;
    for &(from, to) in pairs {
        if low.contains(from) {
            let cand = low.replace(from, to);
            if let Some(&stored) = wl.known.get(cand.as_str())
                && stored != low
            {
                if found.is_some() && found != Some(stored) {
                    return None;
                }
                found = Some(stored);
            }
        }
    }
    found
}

pub fn check_sentence(pack: &Pack, lang: Lang, s: &Sentence<'_>, out: &mut Vec<Hit>) {
    if matches!(lang, Lang::Ja | Lang::Zh) {
        return;
    }
    let wl = list(lang);
    if wl.candidates.is_empty() {
        return;
    }
    let fold_latin = matches!(
        lang,
        Lang::De
            | Lang::Fr
            | Lang::Es
            | Lang::It
            | Lang::Pt
            | Lang::Nl
            | Lang::Af
            | Lang::Pl
            | Lang::Tr
    );
    for (i, t) in s.list.iter().enumerate() {
        if !t.is(WORD) || t.is(OPAQUE | ODD | TIGHT) {
            continue;
        }
        let sentence_start_cap = lang != Lang::De && t.is(CAP) && i == s.first_word;
        // Skip capitalized words mid-sentence (likely proper nouns), except in German.
        if lang != Lang::De && t.is(CAP) && i != s.first_word {
            continue;
        }
        let raw = s.word(i);
        if raw.contains(['\'', '\u{2019}', '-', '.']) {
            continue;
        }
        let low = s.tokens.low(t);
        if wl.known.contains(low) {
            continue;
        }
        // Check language-specific lexicons and productive morphology so real words are never flagged.
        match lang {
            Lang::En => {
                if pack.lexicon.tags(low) != 0
                    || is_en_inflection(low, |w| {
                        w.len() >= 3 && (wl.known.contains(w) || pack.lexicon.tags(w) != 0)
                    })
                {
                    continue;
                }
            }
            Lang::De => {
                if pack.lexicon.tags(low) != 0
                    || is_compound(wl, low, &["s", "n", "es", "en"])
                    || (low.contains('ß') && wl.known.contains(low.replace('ß', "ss").as_str()))
                {
                    continue;
                }
            }
            Lang::Nl | Lang::Af if is_compound(wl, low, &["s", "en"]) => {
                continue;
            }
            Lang::Ta if is_tamil_sandhi(wl, low, s, i) => {
                continue;
            }
            _ => {}
        }

        let mut word_buf = ['\0'; MAX_WORD_CHARS];
        let mut word_len = 0usize;
        let mut overflow = false;
        for c in low.chars() {
            if word_len >= MAX_WORD_CHARS - 1 {
                overflow = true;
                break;
            }
            word_buf[word_len] = c;
            word_len += 1;
        }
        if overflow || word_len < 3 {
            continue;
        }
        let word_chars = &word_buf[..word_len];
        let preserve_cap = |w: &str| {
            if t.is(CAP) && lang != Lang::Ar && lang != Lang::Ur {
                upper_first(w)
            } else {
                w.to_owned()
            }
        };

        // Check A: unique/dominant diacritic restoration for Latin scripts.
        if fold_latin {
            let folded = fold_str(low);
            if let Some(cands) = wl.by_folded.get(&folded) {
                let pick = match cands.as_slice() {
                    [only] => Some(wl.candidates[*only as usize]),
                    [first, second, ..] if (*first as usize + 1) * 5 < (*second as usize + 1) => {
                        Some(wl.candidates[*first as usize])
                    }
                    _ => None,
                };
                if let Some(repl) = pick
                    && repl != low
                {
                    // Avoid suggesting ß -> ss or ss -> ß in German.
                    if lang == Lang::De && repl.replace('ß', "ss") == low.replace('ß', "ss") {
                        continue;
                    }
                    hit(out, "spelling", t.range(), [preserve_cap(repl)]);
                    continue;
                }
            }
        }

        // Check B: 3-char orthographic swaps (u/ó, ż/rz, ه/ة, ي/ى).
        if word_len == 3 {
            if let Some(repl) = known_short_swap(lang, low, wl) {
                hit(out, "spelling", t.range(), [preserve_cap(repl)]);
            }
            continue;
        }

        // Check B2: stack-allocated Unicode Damerau-Levenshtein for length >= 4.
        // Skip tiny dictionaries (e.g. curated Gurmukhi list) where valid inflections
        // are missing and fuzzy edits would rewrite them to nearby forms.
        if wl.candidates.len() < 500 {
            continue;
        }
        // Skip short inflected/agglutinative tokens where false positives are common.
        let min_len = match lang {
            Lang::Tr | Lang::Ko | Lang::Ta | Lang::Te | Lang::Hi | Lang::Pa | Lang::Ur => 5,
            _ => 4,
        };
        if word_len < min_len {
            if let Some(repl) = known_short_swap(lang, low, wl) {
                hit(out, "spelling", t.range(), [preserve_cap(repl)]);
            }
            continue;
        }
        // Only trust distance 2 on long words to stay conservative.
        let max_dist = if word_len >= 8 { 2 } else { 1 };
        let first_key = if fold_latin {
            fold_char(word_chars[0])
        } else {
            word_chars[0]
        };
        let Some(bucket) = wl.by_first.get(&first_key) else {
            continue;
        };
        let mut best: Option<(&'static str, (usize, usize))> = None;
        let mut tied = false;
        let mut cand_buf = ['\0'; MAX_WORD_CHARS];
        for &idx in bucket {
            let cand = wl.candidates[idx as usize];
            // Fast byte-length prefilter before decoding chars.
            if cand.len().abs_diff(low.len()) > max_dist * 4 + 2 {
                continue;
            }
            let mut clen = 0usize;
            let mut cover = false;
            for c in cand.chars() {
                if clen >= MAX_WORD_CHARS - 1 {
                    cover = true;
                    break;
                }
                cand_buf[clen] = c;
                clen += 1;
            }
            if cover || clen.abs_diff(word_len) > max_dist {
                continue;
            }
            let cand_chars = &cand_buf[..clen];
            let d = damerau_chars(word_chars, cand_chars, max_dist);
            if d == 0 || d > max_dist {
                continue;
            }
            // Prefer exact same-letter slips (transposition or doubled/missing repeat letter).
            let slip = same_char_bag(word_chars, cand_chars);
            if sentence_start_cap && !(d == 1 && slip) {
                continue;
            }
            let rank = idx as usize;
            let score = (d * 2 + usize::from(!slip), rank);
            match best {
                Some((_, s)) if score.0 > s.0 => {}
                Some((_, s)) if score.0 == s.0 => {
                    // Only break ties if the earlier candidate is vastly more frequent (5x rank).
                    if (s.1 + 1) * 5 >= (rank + 1) {
                        tied = true;
                    }
                }
                _ => {
                    best = Some((cand, score));
                    tied = false;
                }
            }
        }
        // For German, skip pure ß/ss spelling differences.
        if let Some((repl, _)) = best.filter(|_| !tied)
            && !(lang == Lang::De && repl.replace('ß', "ss") == low.replace('ß', "ss"))
            && !(lang == Lang::Ko
                && word_len < 6
                && repl
                    .chars()
                    .zip(low.chars())
                    .filter(|(a, b)| a != b)
                    .count()
                    > 1)
        {
            hit(out, "spelling", t.range(), [preserve_cap(repl)]);
        }
    }
}
