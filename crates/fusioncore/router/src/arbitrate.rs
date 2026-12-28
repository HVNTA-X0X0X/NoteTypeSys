//! Choosing between, and combining, readings of one line from different engines.
//!
//! Confidence scores are not comparable across engines: PP-OCRv6 reports 0.98 for Cyrillic text it
//! renders as a few Latin look-alikes, and TrOCR writes fluent sentences for illegible ink. So a
//! reading is judged on how much of the crop it explains and on agreement as well as confidence.
use fusion_ocr_backends::{CharSpan, RecognitionOutput, Script};
use fusion_ocr_core::levenshtein_distance;

use crate::postprocess::ConfidenceSpellCorrector;

/// Characters expected per crop-height of line length, counted by [`density`].
const EXPECTED_DENSITY: f32 = 1.4;

/// Characters per unit of `width / height`, with full-width characters counted twice.
pub fn density(text: &str, width: u32, height: u32) -> f32 {
    let n: f32 = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match Script::of_char(c) {
            Some(Script::Cjk | Script::Hangul) => 2.0,
            _ => 1.0,
        })
        .sum();
    n / (width as f32 / height.max(1) as f32).max(0.5)
}

/// Confidence discounted when the text is too short to account for the crop.
pub fn explained_confidence(out: &RecognitionOutput, width: u32, height: u32) -> f32 {
    let d = density(&out.text, width, height) / EXPECTED_DENSITY;
    out.confidence * d.clamp(0.0, 1.0).sqrt()
}

/// Whether a PP-OCRv6 reading looks like text in a script the model does not know.
pub fn is_suspicious(out: &RecognitionOutput, width: u32, height: u32) -> bool {
    out.confidence < 0.90
        || (width > 3 * height && density(&out.text, width, height) < 0.5 * EXPECTED_DENSITY)
}

/// How well a reading in `script` fits the crop, in `[0, 1]`.
///
/// A recognizer run on the wrong script still returns its own letters with fair confidence, but
/// litters words with digits and brackets for the shapes it cannot place.
pub fn script_fit(out: &RecognitionOutput, script: Script, width: u32, height: u32) -> f32 {
    let (mut clean, mut total) = (0usize, 0usize);
    for w in out.text.split_whitespace() {
        let n = w.chars().count();
        let core = w.trim_matches(|c: char| c.is_ascii_punctuation());
        let odd = core
            .chars()
            .any(|c| c.is_ascii_digit() || "[]{}|()<>=@!?".contains(c))
            && core.chars().any(|c| Script::of_char(c) == Some(script));
        total += n;
        clean += if odd { 0 } else { n };
    }
    let clean = clean as f32 / total.max(1) as f32;
    explained_confidence(out, width, height) * script.purity(&out.text) * (0.4 + 0.6 * clean)
}

/// Case-insensitive edit similarity in `[0, 1]`.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let n = a.chars().count().max(b.chars().count());
    if n == 0 {
        return 1.0;
    }
    1.0 - levenshtein_distance(&a, &b) as f32 / n as f32
}

/// Outcome of [`merge_readings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Base,
    Other,
    Voted,
}

/// Combine a primary reading with a second opinion on the same line.
///
/// - Similar readings with matching word counts are merged word by word.
/// - Otherwise one reading wins outright, and an engine that disagrees completely needs a clear
///   confidence lead, because that is what a hallucination looks like.
pub fn merge_readings(
    base: &RecognitionOutput,
    other: &RecognitionOutput,
    width: u32,
    height: u32,
    lexicon: &ConfidenceSpellCorrector,
) -> (RecognitionOutput, Verdict) {
    if other.text.trim().is_empty() {
        return (base.clone(), Verdict::Base);
    }
    let sim = similarity(&base.text, &other.text);
    let (bw, ow) = (words(base), words(other));
    if sim >= 0.6 && bw.len() == ow.len() && !base.chars.is_empty() {
        return vote_words(base, &bw, &ow, lexicon);
    }
    let lead =
        explained_confidence(other, width, height) - explained_confidence(base, width, height);
    if lead > if sim < 0.3 { 0.15 } else { 0.0 } {
        (other.clone(), Verdict::Other)
    } else {
        (base.clone(), Verdict::Base)
    }
}

/// A whitespace-delimited word with its mean confidence and position.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub confidence: f32,
    /// Extent along the crop, when the engine reports positions.
    pub span: Option<(f32, f32)>,
}

pub fn words(out: &RecognitionOutput) -> Vec<Word> {
    if out.chars.is_empty() {
        return out
            .text
            .split_whitespace()
            .map(|w| Word {
                text: w.into(),
                confidence: out.confidence,
                span: None,
            })
            .collect();
    }
    out.chars
        .split(|c| c.text.trim().is_empty())
        .filter(|g| !g.is_empty())
        .map(|g| Word {
            text: g.iter().map(|c| c.text.as_str()).collect(),
            confidence: g.iter().map(|c| c.confidence).sum::<f32>() / g.len() as f32,
            span: Some((
                g.iter().map(|c| c.u0).fold(1.0, f32::min),
                g.iter().map(|c| c.u1).fold(0.0, f32::max),
            )),
        })
        .collect()
}

/// Inverse of [`words`]: build a reading from words with known positions.
pub fn from_words(words: &[Word]) -> RecognitionOutput {
    let mut chars: Vec<CharSpan> = Vec::with_capacity(words.len() * 2);
    for w in words {
        let (u0, u1) = w.span.unwrap_or((0.0, 1.0));
        if !chars.is_empty() {
            chars.push(CharSpan {
                text: " ".into(),
                confidence: 1.0,
                u0,
                u1: u0,
            });
        }
        chars.push(CharSpan {
            text: w.text.clone(),
            confidence: w.confidence,
            u0,
            u1,
        });
    }
    let letters = |w: &Word| w.text.chars().count() as f32;
    let total: f32 = words.iter().map(letters).sum();
    RecognitionOutput {
        text: chars.iter().map(|c| c.text.as_str()).collect(),
        confidence: words.iter().map(|w| w.confidence * letters(w)).sum::<f32>() / total.max(1.0),
        latex: None,
        chars,
    }
}

/// Runs of neighbouring words, as index ranges, that a single-script engine probably could not
/// read because they are in another script. `Аппа Іее` for `Anna Lee` shows why neighbours of a
/// clearly failed word count as well when they are not fully convincing themselves.
pub fn foreign_runs(words: &[Word]) -> Vec<std::ops::Range<usize>> {
    let has_letters = |w: &Word| w.text.chars().any(char::is_alphabetic);
    let failed = |w: &Word| w.confidence < 0.88;
    let unsure = |w: &Word| failed(w) || (w.confidence < 0.93 && w.text.chars().count() >= 3);
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let start = i;
        while i < words.len() && unsure(&words[i]) {
            i += 1;
        }
        let run = &words[start..i];
        if run.iter().any(failed) && run.iter().any(has_letters) {
            out.push(start..i);
        }
        i = i.max(start + 1);
    }
    out
}

fn vote_words(
    base: &RecognitionOutput,
    bw: &[Word],
    ow: &[Word],
    lexicon: &ConfidenceSpellCorrector,
) -> (RecognitionOutput, Verdict) {
    let score = |w: &Word| w.confidence + if lexicon.contains(&w.text) { 0.12 } else { 0.0 };
    let mut chars: Vec<CharSpan> = Vec::new();
    let mut changed = false;
    let mut total = 0.0;
    for (b, o) in bw.iter().zip(ow) {
        let agree = b.text == o.text;
        // Digits have no dictionary to settle a dispute, so keep the primary engine's.
        let numeric = b.text.chars().any(|c| c.is_ascii_digit());
        let take_other = !agree && !numeric && score(o) > score(b) + 0.05;
        let win = if take_other { o } else { b };
        changed |= take_other;
        // Independent engines agreeing is stronger evidence than either score.
        let confidence = if agree {
            1.0 - (1.0 - b.confidence) * (1.0 - o.confidence)
        } else {
            win.confidence
        };
        total += confidence;
        let (u0, u1) = b.span.unwrap_or((0.0, 1.0));
        if !chars.is_empty() {
            chars.push(CharSpan {
                text: " ".into(),
                confidence: 1.0,
                u0,
                u1: u0,
            });
        }
        chars.push(CharSpan {
            text: win.text.clone(),
            confidence,
            u0,
            u1,
        });
    }
    if !changed {
        let mut out = base.clone();
        if !bw.is_empty() {
            out.confidence = total / bw.len() as f32;
        }
        return (out, Verdict::Base);
    }
    let out = RecognitionOutput {
        text: chars.iter().map(|c| c.text.as_str()).collect(),
        confidence: total / bw.len().max(1) as f32,
        latex: None,
        chars,
    };
    (out, Verdict::Voted)
}

/// Whether text is a fragment of source code, which shares many symbols with formulas.
pub fn looks_like_code(text: &str) -> bool {
    let t = text.trim_end();
    const TOKENS: [&str; 12] = [
        "==", "!=", "=>", "->", "::", "//", "&&", "||", "++", "+=", "();", "()",
    ];
    // `snake_case` or `name.method(`, unlike `x_1`.
    let c: Vec<char> = t.chars().collect();
    let word = |i: usize| c.get(i).is_some_and(|c| c.is_ascii_alphabetic());
    let joined = (2..c.len()).any(|i| {
        (c[i] == '_' || c[i] == '.') && word(i - 1) && word(i - 2) && word(i + 1) && word(i + 2)
    });
    // A call such as `max(0, x)`; formulas put parentheses after single letters and `sin`.
    const MATH_CALLS: [&str; 9] = ["sin", "cos", "tan", "cot", "sec", "log", "ln", "exp", "det"];
    let call = t.match_indices('(').any(|(i, _)| {
        let name = t[..i]
            .rsplit(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("");
        name.len() >= 3
            && name.chars().all(|c| c.is_ascii_lowercase())
            && !MATH_CALLS.contains(&name)
    });
    call || t.ends_with([';', '{', '}'])
        || t.contains('"')
        || joined
        || TOKENS.iter().any(|k| t.contains(k))
}

/// Whether text is an amount, date, phone or reference number, as found on forms, whose ruled
/// lines look like fraction bars.
pub fn looks_like_data(text: &str) -> bool {
    if text.contains(['$', '#', '€', '£']) {
        return true;
    }
    let groups = |sep: &'static [char]| {
        text.split(move |c: char| !(c.is_ascii_alphanumeric() || sep.contains(&c)))
            .map(move |w| w.split(sep).filter(|p| !p.is_empty()).collect::<Vec<_>>())
    };
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    // 21-Jan-00, 12/10/96, 212-450-4000, 335-7150
    let dashed = groups(&['-', '/']).any(|g| {
        let long =
            g.len() == 2 && digits(g[0]) && digits(g[1]) && g[0].len() >= 3 && g[1].len() >= 3;
        long || g.len() == 3
            && digits(g[0])
            && digits(g[2])
            && g[2].len() >= 2
            && (digits(g[1]) || g[1].len() == 3)
    });
    // 1,045.00
    let thousands = groups(&[',']).any(|g| {
        g.len() >= 2
            && g.iter().all(|p| digits(p))
            && g[0].len() <= 3
            && g[1..].iter().all(|p| p.len() == 3)
    });
    dashed || thousands
}

/// Whether LaTeX read from a region is really ordinary text or a ruled table.
pub fn latex_is_text(tex: &str) -> bool {
    if [r"\texttt", r"\underline", r"\hline"]
        .iter()
        .any(|k| tex.contains(k))
    {
        return true;
    }
    // Letters set upright one by one, `\mathrm { S e c t i o n }`, spell a word.
    [r"\mathrm", r"\textrm", r"\text", r"\mathbf"]
        .iter()
        .any(|k| {
            tex.split(k).skip(1).any(|rest| {
                let inner = rest
                    .trim_start()
                    .strip_prefix('{')
                    .and_then(|r| r.split('}').next());
                inner.is_some_and(|w| w.chars().filter(char::is_ascii_alphabetic).count() >= 5)
            })
        })
}

/// Whether LaTeX holds anything that plain text could not, such as an index, a root or `\sin`.
pub fn is_mathematical(tex: &str) -> bool {
    // Letters in another typeface, brackets and gaps are found in text as well.
    const PLAIN: [&str; 14] = [
        "mathrm", "mathbf", "mathit", "mathsf", "mathcal", "text", "textbf", "textit", "textrm",
        "left", "right", "quad", "small", "cdot",
    ];
    tex.contains(['^', '_'])
        || tex.split('\\').skip(1).any(|rest| {
            let name: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
            !name.is_empty() && !PLAIN.contains(&name.as_str())
        })
}

/// Whether a formula is typed in plain characters, as in `E = mc^2`. Raised digits are never read
/// as `^`, so the text is right as it stands, while a LaTeX engine would draw the `^`.
pub fn is_typed_formula(text: &str, confidence: f32) -> bool {
    confidence >= 0.85 && text.contains('^')
}

/// Whether a run of letters in an equation is an integral whose sign was read as `f`: `∫v du`
/// becomes `fvdu`.
pub fn is_misread_integral(run: &str) -> bool {
    let c: Vec<char> = run.chars().collect();
    (4..=6).contains(&c.len()) && c[0] == 'f' && c[c.len() - 2] == 'd'
}

/// Whether text recognized on a line is a formula that should be read by a LaTeX engine.
pub fn looks_like_math(text: &str, confidence: f32) -> bool {
    const STRONG: &[char] = &[
        '∫', '√', '∞', '∂', '∑', '∏', '∇', '∮', 'Π', 'Σ', '∈', '∪', '∩',
    ];
    const WEAK: &[char] = &[
        '±', 'π', '≤', '≥', '≠', '≈', '×', '÷', 'θ', 'α', 'β', 'λ', 'σ', '=',
    ];
    // Prose that merely mentions a symbol ("π day", "a ≈ b holds when") must stay prose.
    const FUNCTIONS: &[&str] = &[
        "sin", "cos", "tan", "log", "lim", "exp", "max", "min", "mod", "det",
    ];
    if looks_like_code(text) || looks_like_data(text) || is_typed_formula(text, confidence) {
        return false;
    }
    let equation = text.contains('=');
    let mut prose = 0usize;
    let mut tokens = 0usize;
    for w in text.split_whitespace() {
        tokens += 1;
        let core = w.trim_matches(|c: char| !c.is_alphanumeric());
        prose += usize::from(
            core.chars().count() >= 3
                && core.chars().all(char::is_alphabetic)
                && !FUNCTIONS.contains(&core.to_lowercase().as_str())
                && !(equation && is_misread_integral(core)),
        );
    }
    if tokens == 0 || prose * 3 > tokens || prose >= 3 {
        return false;
    }
    if text.chars().any(|c| STRONG.contains(&c)) {
        return true;
    }
    let weak = text.chars().filter(|c| WEAK.contains(c)).count();
    let scripts =
        text.contains('^') || text.contains('_') || text.chars().any(|c| "²³⁴ⁿ₀₁₂".contains(c));
    let operators = text.chars().filter(|c| "+-−–*/<>()".contains(*c)).count();
    (weak >= 1 && (scripts || operators >= 1)) || (confidence < 0.90 && weak + operators >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_entries_are_not_formulas() {
        for t in [
            "$1,045.00",
            "Phone #",
            "335-7150",
            "212-450-4000",
            "21-Jan-00",
            "12/10/96",
            "35,000",
        ] {
            assert!(looks_like_data(t), "{t}");
        }
        for t in [
            "a/b", "x^2 - 1", "f(1,2)", "3-2", "n/2-1", "10-12", "b-c-a", "= 100",
        ] {
            assert!(!looks_like_data(t), "{t}");
        }
        assert!(latex_is_text(r"\frac { \mathrm { S e c t i o n } } { 2 }"));
        assert!(!latex_is_text(
            r"\frac { \mathrm { d } x } { \mathrm { m a x } }"
        ));
    }

    #[test]
    fn plain_text_set_as_latex_is_not_mathematical() {
        for t in [r"\sin(kr)", r"n \times 3", "x_{1}", r"\tan \mu"] {
            assert!(is_mathematical(t), "{t}");
        }
        for t in ["AB", r"\mathrm{OK}", r"\left( 3 \right)", r"\text{a b}"] {
            assert!(!is_mathematical(t), "{t}");
        }
    }

    fn out(text: &str, confidence: f32) -> RecognitionOutput {
        RecognitionOutput {
            text: text.into(),
            confidence,
            ..Default::default()
        }
    }

    fn spaced(text: &str, confidence: f32) -> RecognitionOutput {
        let n = text.chars().count() as f32;
        let chars = text
            .chars()
            .enumerate()
            .map(|(i, c)| CharSpan {
                text: c.into(),
                confidence,
                u0: i as f32 / n,
                u1: (i + 1) as f32 / n,
            })
            .collect();
        RecognitionOutput {
            text: text.into(),
            confidence,
            latex: None,
            chars,
        }
    }

    #[test]
    fn confident_but_sparse_reading_is_suspicious() {
        // What PP-OCRv6 returned for a 20-heights-long Russian line.
        assert!(is_suspicious(&out("a , a kk", 0.98), 800, 40));
        assert!(!is_suspicious(
            &out("Budget: $1,250.00 (due 2026-03-15)", 0.99),
            640,
            40
        ));
        assert!(!is_suspicious(
            &out("今天的会议讨论了新的研究计划", 0.99),
            560,
            40
        ));
        assert!(!is_suspicious(&out("Hi", 0.99), 70, 40));
    }

    #[test]
    fn right_script_outscores_a_confident_wrong_one() {
        let thai = out("(ล๐ภุพต พล 6๐6 ลพหท ๐6๓ฒ>๓เลภเห หอธ๒เท็ ทภล6ห", 0.81);
        let greek = out("Η φωτοσύνθεση μετατρέπει το φως σε ενέργεια", 0.69);
        assert!(
            script_fit(&greek, Script::Greek, 800, 40) > script_fit(&thai, Script::Thai, 800, 40)
        );
    }

    #[test]
    fn votes_per_word_and_ignores_fluent_hallucinations() {
        let lex = ConfidenceSpellCorrector::default();
        let (o, v) = merge_readings(
            &spaced("the algoritm 128", 0.7),
            &spaced("the algorithm 129", 0.8),
            400,
            40,
            &lex,
        );
        assert_eq!((o.text.as_str(), v), ("the algorithm 128", Verdict::Voted));

        let base = out("xq 17 zr", 0.62);
        let (o, v) = merge_readings(&base, &out("in the house of", 0.70), 200, 40, &lex);
        assert_eq!((o.text.as_str(), v), ("xq 17 zr", Verdict::Base));
    }

    #[test]
    fn finds_foreign_words_in_a_line() {
        let w = |text: &str, confidence| Word {
            text: text.into(),
            confidence,
            span: Some((0.0, 1.0)),
        };
        let line = [
            w("отчёт", 0.96),
            w("на", 0.96),
            w("почту", 0.93),
            w("Аппа", 0.92),
            w("Іее", 0.75),
        ];
        assert_eq!(foreign_runs(&line), std::slice::from_ref(&(3..5)));
        assert!(foreign_runs(&line[..4]).is_empty());
        let out = from_words(&line);
        assert_eq!(out.text, "отчёт на почту Аппа Іее");
        assert_eq!(words(&out).len(), 5);
    }

    #[test]
    fn math_detection_ignores_prose() {
        assert!(looks_like_math("∫ e(-x) dx = √π / 2", 0.95));
        assert!(looks_like_math("E = mc² + p² / 2m", 0.95));
        // Typed notation is readable as it is.
        assert!(!looks_like_math("E = mc^2 + p^2 / 2m", 0.95));
        assert!(looks_like_math("fudv=uv− fvdu", 0.87));
        assert!(!looks_like_math("Tesseract", 0.6));
        assert!(!looks_like_math(
            "let total: u32 = items.iter().sum();",
            0.95
        ));
        assert!(!looks_like_math("println!(\"total = {}\", total);", 0.85));
        assert!(looks_like_code("y = max(0, min(255, int(v + 0.5)))"));
        assert!(!looks_like_code("f(x) = x_1 + 2"));
        assert!(!looks_like_code("sin(x) + P(A)"));
        assert!(!looks_like_math("Budget: $1,250.00 (due 2026-03-15)", 0.99));
        assert!(!looks_like_math("The value of π is irrational", 0.99));
        assert!(!looks_like_math("Energy equivalence relation:", 0.7));
    }
}
