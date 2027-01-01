//! Runs the production editor's autocorrect pipeline, with the expected document language hint.
//! This is a diagnostic report; no production code is changed or mocked.
#[allow(dead_code)]
#[path = "../../../src/engine/autocorrect.rs"]
mod autocorrect;

use autocorrect::{AutocorrectPipeline, CheckOptions, TextFix};
use notesys_grammar::Lang;

fn apply(text: &str, fixes: &[TextFix]) -> String {
    let mut fixed = text.to_owned();
    // Production fixes use ranges in the original text; check that all ranges are valid.
    let mut end = text.len();
    for fix in fixes.iter().rev() {
        assert!(fix.range.end <= end && fix.range.start <= fix.range.end);
        assert_eq!(&text[fix.range.clone()], fix.original);
        fixed.replace_range(fix.range.clone(), &fix.replacement);
        end = fix.range.start;
    }
    fixed
}

fn main() {
    let mut pipeline = AutocorrectPipeline::default();
    // errors, exact after applying every fix, flagged errors, controls, clean, exact without hint.
    let mut stats = [[0usize; 6]; 20];
    println!(
        "case\tlang\tgold\tbad\texact_hinted\texact_unhinted\tclean_ok\tfixes_bad\tfixes_clean"
    );
    for (i, line) in include_str!("../tests/holdout_corpus.tsv")
        .lines()
        .enumerate()
    {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3);
        let [code, bad, gold] = [fields[0], fields[1], fields[2]];
        let lang = Lang::from_code(code).unwrap();
        let s = &mut stats[lang as usize];
        pipeline.options = CheckOptions::default().for_document(Some(code));
        let fixes = pipeline.check(bad);
        let exact = !bad.is_empty() && apply(bad, &fixes) == gold;
        let controls = pipeline.check(gold);
        let clean = controls.is_empty();
        pipeline.options = CheckOptions::default();
        let unhinted = !bad.is_empty() && apply(bad, &pipeline.check(bad)) == gold;
        if !bad.is_empty() {
            s[0] += 1;
            s[1] += usize::from(exact);
            s[2] += usize::from(!fixes.is_empty());
            s[5] += usize::from(unhinted);
        }
        s[3] += 1;
        s[4] += usize::from(clean);
        println!(
            "{i}\t{code}\t{gold}\t{bad}\t{exact}\t{unhinted}\t{clean}\t{fixes:?}\t{controls:?}"
        );
    }
    println!("SUMMARY\tlang\terrors\texact_hinted\tflagged\tcontrols\tclean_ok\texact_unhinted");
    for lang in Lang::ALL {
        let [n, exact, flagged, controls, clean, unhinted] = stats[*lang as usize];
        assert_eq!(n, 5);
        assert_eq!(controls, 7);
        println!(
            "SUMMARY\t{}\t{n}\t{exact}\t{flagged}\t{controls}\t{clean}\t{unhinted}",
            lang.code()
        );
    }
}
