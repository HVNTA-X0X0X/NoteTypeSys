//! Original multilingual regression corpus. No external benchmark or native review is implied.
use notesys_grammar::{Checker, Lang};

#[test]
fn exact_multilingual_corrections_and_clean_controls() {
    let mut checker = Checker::default();
    let mut totals = [0usize; 20];
    let mut corrected = 0;
    let mut clean = 0;
    let mut failures = Vec::new();
    for (row, line) in include_str!("rc_corpus.tsv").lines().enumerate() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "row {}", row + 1);
        let lang = Lang::from_code(fields[0]).unwrap();
        let (bad, good) = (fields[1], fields[2]);
        totals[lang as usize] += 1;
        let found = checker.check_as(bad, lang);
        // Check a precise replacement, not merely whether some unrelated finding exists.
        let exact = found.iter().any(|f| {
            f.to.iter().any(|suggestion| {
                let mut fixed = bad.to_owned();
                fixed.replace_range(f.range.clone(), suggestion);
                fixed == good
            })
        });
        corrected += usize::from(exact);
        if !exact {
            failures.push(format!(
                "{} row {} correction: {found:?}",
                lang.code(),
                row + 1
            ));
        }
        let control = checker.check_as(good, lang);
        clean += usize::from(control.is_empty());
        if !control.is_empty() {
            failures.push(format!(
                "{} row {} clean: {control:?}",
                lang.code(),
                row + 1
            ));
        }
    }
    assert!(totals.iter().all(|&n| n >= 3));
    let total: usize = totals.iter().sum();
    println!("Exact correction: {corrected}/{total}; clean controls: {clean}/{total}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn phrase_rules_never_edit_protected_tokens() {
    let mut checker = Checker::default();
    for (lang, word) in [
        (Lang::Ja, "シュミレーション"),
        (Lang::Zh, "在接再厉"),
        (Lang::Ko, "몇일"),
    ] {
        for protected in [
            format!("`{word}`"),
            format!("https://example.invalid/{word}"),
            format!("[[{word}]]"),
        ] {
            assert!(checker.check_as(&protected, lang).is_empty(), "{protected}");
        }
        assert!(!checker.check_as(word, lang).is_empty(), "{word}");
    }
}
