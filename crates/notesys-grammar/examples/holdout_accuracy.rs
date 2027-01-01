//! A diagnostic, not a CI pass/fail test. The examples are original and not native-reviewed.
//! Run with cargo run --release -p notesys-grammar --example holdout_accuracy.
use notesys_grammar::{Checker, Finding, Lang, detect};

fn matches(text: &str, gold: &str, f: &Finding, replacement: &str) -> bool {
    let mut fixed = text.to_owned();
    fixed.replace_range(f.range.clone(), replacement);
    fixed == gold
}

fn main() {
    let mut checker = Checker::default();
    // error count, any exact, first suggestion exact, clean count, clean pass,
    // correct detection on clean inputs (without and with a language hint).
    let mut stats = [[0usize; 7]; 20];
    println!(
        "case\tlang\tgold\tbad\tany_exact\tfirst_exact\tclean_ok\tdetected_clean\tdetected_hint\tfindings_bad\tfindings_clean"
    );
    for (i, line) in include_str!("../tests/holdout_corpus.tsv")
        .lines()
        .enumerate()
    {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        let lang = Lang::from_code(fields.next().unwrap()).unwrap();
        let bad = fields.next().unwrap();
        let gold = fields.next().unwrap();
        assert!(fields.next().is_none());
        let s = &mut stats[lang as usize];
        let errors = if bad.is_empty() {
            Vec::new()
        } else {
            checker.check_as(bad, lang)
        };
        let any = errors
            .iter()
            .any(|f| f.to.iter().any(|r| matches(bad, gold, f, r)));
        let first = errors
            .iter()
            .any(|f| f.to.first().is_some_and(|r| matches(bad, gold, f, r)));
        if !bad.is_empty() {
            s[0] += 1;
            s[1] += usize::from(any);
            s[2] += usize::from(first);
        }
        let controls = checker.check_as(gold, lang);
        let clean_ok = controls.is_empty();
        let detected = detect(gold, None) == Some(lang);
        let hinted = detect(gold, Some(lang)) == Some(lang);
        s[3] += 1;
        s[4] += usize::from(clean_ok);
        s[5] += usize::from(detected);
        s[6] += usize::from(hinted);
        println!(
            "{i}\t{}\t{gold}\t{bad}\t{any}\t{first}\t{clean_ok}\t{detected}\t{hinted}\t{errors:?}\t{controls:?}",
            lang.code()
        );
    }
    println!(
        "SUMMARY\tlang\terrors\tany_exact\tfirst_exact\tcontrols\tclean_ok\tdetect_unhinted\tdetect_hinted"
    );
    for lang in Lang::ALL {
        let [n, any, first, controls, clean, detected, hinted] = stats[*lang as usize];
        assert_eq!(n, 5);
        assert_eq!(controls, 7);
        println!(
            "SUMMARY\t{}\t{n}\t{any}\t{first}\t{controls}\t{clean}\t{detected}\t{hinted}",
            lang.code()
        );
    }
}
