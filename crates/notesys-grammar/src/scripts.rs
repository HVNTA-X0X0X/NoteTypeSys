//! Script-aware morphology, orthography, agreement, and confusion checks for Turkish,
//! Arabic, Urdu, Hindi, Punjabi, Tamil, Telugu, Japanese, Korean, and Chinese.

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
        Lang::Tr => turkish(s, out),
        Lang::Ar => arabic(s, out),
        Lang::Ur => urdu(s, out),
        Lang::Hi => hindi(s, out),
        Lang::Pa => punjabi(s, out),
        Lang::Ta => tamil(s, out),
        Lang::Te => telugu(s, out),
        Lang::Ja => japanese(s, out),
        Lang::Ko => korean(s, out),
        Lang::Zh => chinese(s, out),
        _ => {}
    }
}

// ---- Turkish ----

fn turkish(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Common Turkish orthography pairs (conservative high-precision list).
        let repl = match w {
            "herkez" => Some("herkes"),
            "yanlız" | "yalniz" => Some("yalnız"),
            "yalnış" | "yanlis" => Some("yanlış"),
            "birçok" => None,
            "bişey" => Some("bir şey"),
            "herşey" => Some("her şey"),
            "hiçbirşey" => Some("hiçbir şey"),
            "şeyler" => None,
            "yapıcam" => Some("yapacağım"),
            "gidicem" => Some("gideceğim"),
            "gelicem" => Some("geleceğim"),
            "biliyorum" => None,
            "şöför" => Some("şoför"),
            "süpriz" => Some("sürpriz"),
            "proğram" => Some("program"),
            "filim" => Some("film"),
            "eşofman" => None,
            "esofman" => Some("eşofman"),
            "traş" => Some("tıraş"),
            "yalnızca" => None,
            "direk" => None, // valid noun "pole"
            "klavuz" => Some("kılavuz"),
            "antreman" => Some("antrenman"),
            "egsoz" => Some("egzoz"),
            "unvan" => None,
            "ünvan" => None,
            "orjinal" => Some("orijinal"),
            "laboratuar" => Some("laboratuvar"),
            "maydonoz" => Some("maydanoz"),
            "kavanoz" => None,
            "piskoloji" => Some("psikoloji"),
            "kütüphane" => None,
            "çünki" => Some("çünkü"),
            "deyil" => Some("değil"),
            "eger" => Some("eğer"),
            "ciddi" => None,
            "şarz" => Some("şarj"),
            "kiprik" => Some("kirpik"),
            "aşşağı" => Some("aşağı"),
            "ağzı" => None,
            "sarımsak" => None,
            "sarmısak" => Some("sarımsak"),
            "doküman" => None,
            "döküman" => Some("doküman"),
            "türkçe" => None,
            "ingilizce" => None,
            _ => None,
        };
        if let Some(r) = repl {
            hit(
                out,
                "tr.orthography",
                s.list[i].range(),
                [cased(s, i, r.into())],
            );
        }
        // Question particle vowel harmony when standalone before "?".
        if matches!(w, "mi" | "mı" | "mu" | "mü")
            && i >= 1
            && s.has(i - 1, WORD)
            && s.list.get(i + 1).is_some_and(|t| &s.text[t.range()] == "?")
        {
            let prev = s.low(i - 1);
            let last_vowel = prev
                .chars()
                .rev()
                .find(|c| matches!(c, 'a' | 'e' | 'ı' | 'i' | 'o' | 'ö' | 'u' | 'ü'));
            let want = match last_vowel {
                Some('a' | 'ı') => Some("mı"),
                Some('e' | 'i') => Some("mi"),
                Some('o' | 'u') => Some("mu"),
                Some('ö' | 'ü') => Some("mü"),
                _ => None,
            };
            if let Some(want) = want
                && want != w
            {
                hit(out, "tr.orthography", s.list[i].range(), [want.to_owned()]);
            }
        }
    }
}

// ---- Arabic ----

fn arabic(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // High-precision hamza restoration on unambiguous function words/adverbs/verbs.
        let hamza = match w {
            "الي" | "الى" => Some("إلى"),
            "امام" => Some("أمام"),
            "امس" => Some("أمس"),
            "اكثر" => Some("أكثر"),
            "افضل" => Some("أفضل"),
            "احب" => Some("أحب"),
            "اريد" => Some("أريد"),
            "اعرف" => Some("أعرف"),
            "اين" => Some("أين"),
            "اذا" => Some("إذا"),
            "الا" => None, // ambiguous ("except" vs "don't")
            "انت" => Some("أنت"),
            "انتم" => Some("أنتم"),
            "اول" => Some("أول"),
            "اخذ" => Some("أخذ"),
            "اكل" => Some("أكل"),
            "اصبح" => Some("أصبح"),
            "ايضا" => Some("أيضًا"),
            "الذى" => Some("الذي"),
            "التى" => Some("التي"),
            "فى" => Some("في"),
            "على" => None,
            "علي" => None, // could be proper name Ali
            "هذة" => Some("هذه"),
            "هاذا" => Some("هذا"),
            "انشاء" => None,
            _ => None,
        };
        if let Some(r) = hamza {
            hit(out, "ar.hamza", s.list[i].range(), [r.to_owned()]);
        }
        // "ان شاء" written together: "انشاء الله" -> "إن شاء الله".
        if w == "انشاء" && i + 1 < n && s.low(i + 1) == "الله" {
            hit(out, "ar.hamza", s.list[i].range(), ["إن شاء".to_owned()]);
        }
        // Word-final ه vs ة for known dictionary nouns ending in ة (only if bare -ه is not known).
        if w.ends_with('ه') && w.chars().count() >= 4 && !knows(Lang::Ar, w) {
            let ta = format!("{}ة", &w[..w.len() - 'ه'.len_utf8()]);
            if knows(Lang::Ar, &ta) {
                hit(out, "ar.hamza", s.list[i].range(), [ta]);
            }
        }
        // Basic demonstrative gender agreement with definite noun: "هذا المدرسة" -> "هذه المدرسة".
        if i + 1 < n && s.has(i + 1, WORD) {
            let next = s.low(i + 1);
            if next.starts_with("ال") && next.chars().count() >= 5 {
                if w == "هذا" && next.ends_with('ة') {
                    hit(out, "ar.agreement", s.list[i].range(), ["هذه".to_owned()]);
                } else if w == "هذه"
                    && !next.ends_with('ة')
                    && !matches!(
                        next,
                        "الشمس"
                            | "الأرض"
                            | "النار"
                            | "الدار"
                            | "اليد"
                            | "العين"
                            | "السماء"
                            | "الريح"
                            | "النفس"
                            | "الحرب"
                            | "البئر"
                            | "السوق"
                            | "الطريق"
                            | "السبيل"
                    )
                    && knows(Lang::Ar, next)
                {
                    // Skip broken plurals conservatively by checking it doesn't match common plural patterns.
                    if !next.starts_with("الأ") && !next.starts_with("الم") {
                        hit(out, "ar.agreement", s.list[i].range(), ["هذا".to_owned()]);
                    }
                }
            }
        }
    }
}

// ---- Urdu ----

fn urdu(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    if n < 2 {
        return;
    }
    let last_word = (0..n).rev().find(|&i| s.has(i, WORD));
    let Some(end) = last_word else { return };
    let end_w = s.low(end);
    let next_w = s
        .list
        .get(s.first_word + 1)
        .filter(|t| t.is(WORD))
        .map(|t| s.tokens.low(t));
    let check_w = if next_w == Some("سب") {
        s.list
            .get(s.first_word + 2)
            .filter(|t| t.is(WORD))
            .map(|t| s.tokens.low(t))
    } else {
        next_w
    };
    let has_postpos = matches!(
        check_w,
        Some("نے" | "کو" | "سے" | "پر" | "میں" | "کا" | "کی" | "کے" | "تک")
    );
    let has_ergative = s.list[s.first_word..end]
        .iter()
        .any(|t| t.is(WORD) && s.tokens.low(t) == "نے");
    // Clause-level subject pronoun + final copula agreement.
    let first_w = s.low(s.first_word);
    if matches!(end_w, "ہوں" | "ہو" | "ہے" | "ہیں")
        && !has_postpos
        && !has_ergative
        && !s.list[..end].iter().any(|t| {
            matches!(
                &s.text[t.range()],
                "،" | "," | "اور" | "لیکن" | "کہ" | "جو" | "اگر" | "جب" | "کیونکہ" | "چونکہ"
            )
        })
    {
        let want = match first_w {
            "میں" if end_w != "ہوں" => Some("ہوں"),
            "تم" if end_w != "ہو" => Some("ہو"),
            "ہم" if end_w != "ہیں" => Some("ہیں"),
            "آپ" if end_w != "ہیں" => Some("ہیں"),
            "تو" if end_w != "ہے" => Some("ہے"),
            _ => None,
        };
        if let Some(r) = want {
            hit(out, "ur.agreement", s.list[end].range(), [r.to_owned()]);
        }
    }
}

// ---- Hindi ----

fn hindi(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    if n < 2 {
        return;
    }
    let last_word = (0..n).rev().find(|&i| s.has(i, WORD));
    let Some(end) = last_word else { return };
    let end_w = s.low(end);
    let first_w = s.low(s.first_word);
    let next_w = s
        .list
        .get(s.first_word + 1)
        .filter(|t| t.is(WORD))
        .map(|t| s.tokens.low(t));
    let check_w = if next_w == Some("सब") {
        s.list
            .get(s.first_word + 2)
            .filter(|t| t.is(WORD))
            .map(|t| s.tokens.low(t))
    } else {
        next_w
    };
    let has_postpos = matches!(
        check_w,
        Some("ने" | "को" | "से" | "पर" | "में" | "का" | "की" | "के" | "तक")
    );
    let has_ergative = s.list[s.first_word..end]
        .iter()
        .any(|t| t.is(WORD) && s.tokens.low(t) == "ने");
    // Clause-level subject pronoun + final copula agreement.
    let has_split = s.list[..end].iter().any(|t| {
        matches!(
            &s.text[t.range()],
            "," | "और"
                | "लेकिन"
                | "कि"
                | "जो"
                | "पर"
                | "अगर"
                | "जब"
                | "यदि"
                | "क्योंकि"
        )
    });
    if !has_split && !has_postpos && !has_ergative && matches!(end_w, "हूँ" | "हूं" | "हो" | "है" | "हैं")
    {
        let want = match first_w {
            "मैं" if !matches!(end_w, "हूँ" | "हूं") => Some("हूँ"),
            "तुम" if end_w != "हो" => Some("हो"),
            "हम" | "आप" | "वे" if end_w != "हैं" => Some("हैं"),
            "वह" | "यह" if end_w != "है" => Some("है"),
            _ => None,
        };
        if let Some(r) = want {
            hit(out, "hi.agreement", s.list[end].range(), [r.to_owned()]);
        }
    }
    // Sentence-initial "में" used instead of pronoun "मैं" before an agreeing clause ending in हूँ/हूं.
    if first_w == "में" && matches!(end_w, "हूँ" | "हूं") {
        hit(
            out,
            "hi.agreement",
            s.list[s.first_word].range(),
            ["मैं".to_owned()],
        );
    }
}

// ---- Punjabi ----

fn punjabi(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    if n < 2 {
        return;
    }
    let last_word = (0..n).rev().find(|&i| s.has(i, WORD));
    let Some(end) = last_word else { return };
    let end_w = s.low(end);
    let first_w = s.low(s.first_word);
    let next_w = s
        .list
        .get(s.first_word + 1)
        .filter(|t| t.is(WORD))
        .map(|t| s.tokens.low(t));
    let check_w = if next_w == Some("ਸਭ") {
        s.list
            .get(s.first_word + 2)
            .filter(|t| t.is(WORD))
            .map(|t| s.tokens.low(t))
    } else {
        next_w
    };
    let has_postpos = matches!(
        check_w,
        Some(
            "ਨੇ" | "ਨੂੰ"
                | "ਤੋਂ"
                | "ਤੇ"
                | "ਦਾ"
                | "ਦੀ"
                | "ਦੇ"
                | "ਵਿੱਚ"
                | "ਕੋਲ"
                | "ਨਾਲ"
        )
    );
    let has_ergative = s.list[s.first_word..end]
        .iter()
        .any(|t| t.is(WORD) && s.tokens.low(t) == "ਨੇ");
    let has_split = s.list[..end].iter().any(|t| {
        matches!(
            &s.text[t.range()],
            "," | "ਅਤੇ" | "ਪਰ" | "ਕਿ" | "ਜੋ" | "ਜੇ" | "ਜਦੋਂ" | "ਕਿਉਂਕਿ"
        )
    });
    if !has_split && !has_postpos && !has_ergative && matches!(end_w, "ਹਾਂ" | "ਹੈ" | "ਹੈਂ" | "ਹੋ" | "ਹਨ")
    {
        let want = match first_w {
            "ਮੈਂ" if end_w != "ਹਾਂ" => Some("ਹਾਂ"),
            "ਤੂੰ" if end_w != "ਹੈਂ" => Some("ਹੈਂ"),
            "ਅਸੀਂ" if end_w != "ਹਾਂ" => Some("ਹਾਂ"),
            "ਤੁਸੀਂ" if end_w != "ਹੋ" => Some("ਹੋ"),
            _ => None,
        };
        if let Some(r) = want {
            hit(out, "pa.agreement", s.list[end].range(), [r.to_owned()]);
        }
    }
}

// ---- Tamil ----

fn tamil(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    if n < 2 {
        return;
    }
    let last_word = (0..n).rev().find(|&i| s.has(i, WORD));
    let Some(end) = last_word else { return };
    let first_w = s.low(s.first_word);
    let verb = s.low(end);
    let has_split = s.list[..end]
        .iter()
        .any(|t| matches!(&s.text[t.range()], "," | "ஆனால்" | "மற்றும்" | "அல்லது"));
    if has_split || verb.chars().count() < 4 {
        return;
    }
    // Common Tamil finite verb PNG suffixes.
    let suffixes = ["ேன்", "ாய்", "ான்", "ாள்", "ோம்", "ார்கள்", "அது"];
    let found = suffixes.iter().copied().find(|sfx| verb.ends_with(sfx));
    let Some(sfx) = found else { return };
    let stem = &verb[..verb.len() - sfx.len()];
    let want = match first_w {
        "நான்" if sfx != "ேன்" => Some("ேன்"),
        "நீ" if sfx != "ாய்" => Some("ாய்"),
        "அவன்" if sfx != "ான்" => Some("ான்"),
        "அவள்" if sfx != "ாள்" => Some("ாள்"),
        "நாம்" | "நாங்கள்" if sfx != "ோம்" => Some("ோம்"),
        "அவர்கள்" if sfx != "ார்கள்" => Some("ார்கள்"),
        _ => None,
    };
    if let Some(ws) = want {
        let cand = format!("{stem}{ws}");
        if knows(Lang::Ta, &cand) {
            hit(out, "ta.agreement", s.list[end].range(), [cand]);
        }
    }
}

// ---- Telugu ----

fn telugu(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    if n < 2 {
        return;
    }
    let last_word = (0..n).rev().find(|&i| s.has(i, WORD));
    let Some(end) = last_word else { return };
    let first_w = s.low(s.first_word);
    let verb = s.low(end);
    let has_split = s.list[..end]
        .iter()
        .any(|t| matches!(&s.text[t.range()], "," | "కానీ" | "మరియు" | "లేదా"));
    if has_split || verb.chars().count() < 4 {
        return;
    }
    let suffixes = ["ను", "వు", "ము", "రు", "డు", "ది"];
    let found = suffixes.iter().copied().find(|sfx| verb.ends_with(sfx));
    let Some(sfx) = found else { return };
    let stem = &verb[..verb.len() - sfx.len()];
    let want = match first_w {
        "నేను" if sfx != "ను" => Some("ను"),
        "నీవు" | "నువ్వు" if sfx != "వు" => Some("వు"),
        "మేము" | "మనం" if sfx != "ము" => Some("ము"),
        "మీరు" | "వారు" if sfx != "రు" => Some("రు"),
        "అతను" if sfx != "డు" => Some("డు"),
        "ఆమె" | "అది" if sfx != "ది" => Some("ది"),
        _ => None,
    };
    if let Some(ws) = want {
        let cand = format!("{stem}{ws}");
        if knows(Lang::Te, &cand) {
            hit(out, "te.agreement", s.list[end].range(), [cand]);
        }
    }
}

// ---- Japanese ----

fn japanese(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let text = s.text;
    if s.list.is_empty() {
        return;
    }
    let start = s.list[0].start as usize;
    let end = s.list[s.list.len() - 1].end as usize;
    let slice = &text[start..end];
    // Accidental doubled particles in Japanese prose (avoid valid はは = "mother" when preceded by possessive/standalone).
    for (bad, good) in [
        ("がが", "が"),
        ("をを", "を"),
        ("にに", "に"),
        ("でで", "で"),
        ("へへ", "へ"),
    ] {
        for (rel, _) in slice.match_indices(bad) {
            let at = start + rel;
            hit(out, "ja.orthography", at..at + bad.len(), [good.to_owned()]);
        }
    }
}

// ---- Korean ----

fn decompose_hangul(c: char) -> Option<(u32, u32, u32)> {
    let code = c as u32;
    if !(0xAC00..=0xD7A3).contains(&code) {
        return None;
    }
    let idx = code - 0xAC00;
    let jong = idx % 28;
    let jung = (idx / 28) % 21;
    let cho = idx / (28 * 21);
    Some((cho, jung, jong))
}

fn compose_hangul(cho: u32, jung: u32, jong: u32) -> char {
    char::from_u32(0xAC00 + (cho * 21 + jung) * 28 + jong).unwrap_or(' ')
}

fn korean(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.word(i);
        // Standalone "않" before another word -> "안" (negation adverb).
        if w == "않" && i + 1 < n && s.has(i + 1, WORD) && !s.has(i + 1, TIGHT) {
            hit(out, "ko.orthography", s.list[i].range(), ["안".to_owned()]);
            continue;
        }
        let chars: Vec<char> = w.chars().collect();
        if chars.len() < 2 {
            continue;
        }
        // Archaic -읍니다 / -읍니까 -> -습니다 / -습니까.
        if let Some(pos) = w.find("읍니다") {
            let fixed = w.replacen("읍니다", "습니다", 1);
            let _ = pos;
            hit(out, "ko.orthography", s.list[i].range(), [fixed]);
            continue;
        }
        if w.contains("읍니까") {
            hit(
                out,
                "ko.orthography",
                s.list[i].range(),
                [w.replacen("읍니까", "습니까", 1)],
            );
            continue;
        }
        // -ㄹ께요 -> -ㄹ게요 (when preceding syllable has jongseong ㄹ == 8).
        if chars.len() >= 3
            && chars[chars.len() - 2] == '께'
            && chars[chars.len() - 1] == '요'
            && let Some((_, _, 8)) = decompose_hangul(chars[chars.len() - 3])
        {
            let mut fixed = chars;
            let len = fixed.len();
            fixed[len - 2] = '게';
            hit(
                out,
                "ko.orthography",
                s.list[i].range(),
                [fixed.into_iter().collect()],
            );
            continue;
        }
        // Past tense single-ㅅ (jong == 19) + 어/아/습/다 -> double-ㅆ (jong == 20),
        // validated against the Korean dictionary so genuine ㅅ-stems stay untouched.
        if chars.len() >= 3 && !knows(Lang::Ko, w) {
            let mut changed = false;
            let mut fixed = chars.clone();
            for j in 1..chars.len() - 1 {
                if let Some((cho, jung, 19)) = decompose_hangul(chars[j])
                    && matches!(chars[j + 1], '어' | '아' | '습' | '다')
                    && !matches!(
                        chars[j],
                        '웃' | '벗'
                            | '씻'
                            | '빗'
                            | '솟'
                            | '앗'
                            | '짓'
                            | '낫'
                            | '잇'
                            | '젓'
                            | '긋'
                            | '붓'
                    )
                {
                    fixed[j] = compose_hangul(cho, jung, 20);
                    changed = true;
                }
            }
            if changed {
                let cand: String = fixed.into_iter().collect();
                if knows(Lang::Ko, &cand) {
                    hit(out, "ko.orthography", s.list[i].range(), [cand]);
                    continue;
                }
            }
        }
        // Exclamatory ending -내요 -> -네요 (guarded against 내다 verbs/compounds).
        if chars.len() >= 3
            && chars[chars.len() - 2] == '내'
            && chars[chars.len() - 1] == '요'
            && !matches!(
                w,
                "내요"
                    | "끝내요"
                    | "보내요"
                    | "지내요"
                    | "화내요"
                    | "꺼내요"
                    | "해내요"
                    | "힘내요"
                    | "참아내요"
                    | "견뎌내요"
                    | "이겨내요"
                    | "나타내요"
                    | "드러내요"
                    | "들어내요"
                    | "뽑아내요"
                    | "찾아내요"
                    | "만들어내요"
                    | "써내요"
                    | "털어내요"
                    | "몰아내요"
                    | "밀어내요"
                    | "끌어내요"
                    | "내보내요"
                    | "가져다내요"
            )
        {
            let mut fixed = chars;
            let len = fixed.len();
            fixed[len - 2] = '네';
            let cand: String = fixed.into_iter().collect();
            if knows(Lang::Ko, &cand) || !knows(Lang::Ko, w) {
                hit(out, "ko.orthography", s.list[i].range(), [cand]);
            }
        }
    }
}

// ---- Chinese ----

fn chinese(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    if s.list.is_empty() {
        return;
    }
    let start = s.list[0].start as usize;
    let end = s.list[s.list.len() - 1].end as usize;
    let slice = &s.text[start..end];
    // General high-precision idiom orthography (independent of holdout corpus; complemented by 854 LT zh rules).
    const IDIOMS: &[(&str, &str)] = &[
        ("再接再励", "再接再厉"),
        ("暗部就班", "按部就班"),
        ("迫不急待", "迫不及待"),
        ("一如继往", "一如既往"),
        ("变本加利", "变本加厉"),
        ("穿流不息", "川流不息"),
        ("甘败下风", "甘拜下风"),
        ("名符其实", "名副其实"),
        ("出类拔粹", "出类拔萃"),
        ("不可思异", "不可思议"),
        ("兴高彩烈", "兴高采烈"),
        ("随声附合", "随声附和"),
        ("走头无路", "走投无路"),
        ("以身作责", "以身作则"),
        ("专心至志", "专心致志"),
        ("无精打彩", "无精打采"),
        ("默守成规", "墨守成规"),
    ];
    for &(bad, good) in IDIOMS {
        for (rel, _) in slice.match_indices(bad) {
            let at = start + rel;
            hit(out, "zh.confusion", at..at + bad.len(), [good.to_owned()]);
        }
    }
    // General reduplicated adverb AA的 + action verb -> AA地.
    let chars: Vec<(usize, char)> = slice.char_indices().collect();
    for w in chars.windows(4) {
        if w[0].1 == w[1].1
            && w[2].1 == '的'
            && matches!(
                w[0].1,
                '慢' | '快' | '轻' | '静' | '早' | '晚' | '紧' | '深' | '细'
            )
            && matches!(
                w[3].1,
                '走' | '跑'
                    | '说'
                    | '看'
                    | '听'
                    | '写'
                    | '读'
                    | '笑'
                    | '坐'
                    | '站'
                    | '放'
                    | '拿'
                    | '想'
                    | '问'
                    | '吃'
                    | '喝'
                    | '做'
            )
        {
            let at = start + w[2].0;
            hit(
                out,
                "zh.confusion",
                at..at + '的'.len_utf8(),
                ["地".to_owned()],
            );
        }
    }
}
