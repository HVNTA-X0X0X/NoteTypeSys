//! Deterministic, synthetic grammar quality/latency baseline. Run with --release.
use notesys_grammar::{Checker, Lang};
use std::{hint::black_box, time::Instant};

const FIXTURES: &[(Lang, &str, &str)] = &[
    (Lang::En, "This is is a test.", "This is a test."),
    (Lang::De, "Das ist ist ein Test.", "Das ist ein Test."),
    (Lang::Fr, "C'est un un test.", "C'est un test."),
    (Lang::Es, "Esto es es una prueba.", "Esto es una prueba."),
    (Lang::It, "Questo è è un test.", "Questo è un test."),
    (Lang::Pt, "Isto é é um teste.", "Isto é um teste."),
    (Lang::Nl, "Dit is is een test.", "Dit is een test."),
    (Lang::Pl, "To jest jest kot.", "To jest kot."),
    (Lang::Ru, "Это это тест.", "Это тест."),
    (Lang::Tr, "Bu bu bir test.", "Bu bir test."),
    (Lang::Af, "Dit is is 'n toets.", "Dit is 'n toets."),
    (Lang::Ar, "هذا هذا اختبار.", "هذا اختبار."),
    (Lang::Ur, "یہ یہ ایک جملہ ہے۔", "یہ ایک جملہ ہے۔"),
    (Lang::Hi, "यह यह एक वाक्य है।", "यह एक वाक्य है।"),
    (Lang::Pa, "ਇਹ ਇਹ ਇੱਕ ਵਾਕ ਹੈ।", "ਇਹ ਇੱਕ ਵਾਕ ਹੈ।"),
    (Lang::Ta, "இது இது ஒரு சோதனை.", "இது ஒரு சோதனை."),
    (Lang::Te, "ఇది ఇది పరీక్ష.", "ఇది పరీక్ష."),
    (Lang::Ja, "これはテストです。。", "これはテストです。"),
    (
        Lang::Ko,
        "이것은 이것은 테스트입니다.",
        "이것은 테스트입니다.",
    ),
    (Lang::Zh, "这是测试。。", "这是测试。"),
];

fn percentiles(mut times: Vec<f64>) -> (f64, f64, f64) {
    times.sort_by(f64::total_cmp);
    let n = times.len();
    (times[n / 2], times[(n * 95 / 100).min(n - 1)], times[n - 1])
}

fn main() {
    const ROUNDS: usize = 100;
    let mut checker = Checker::default();
    println!(
        "language\tbad_flagged\tclean_flagged\tuncached_p50_us\tuncached_p95_us\tuncached_max_us\tcached_p50_us\tcached_p95_us"
    );
    let (mut tp, mut fp) = (0, 0);
    for &(lang, bad, good) in FIXTURES {
        let found = checker.check_as(bad, lang);
        let clean = checker.check_as(good, lang);
        let hit = !found.is_empty();
        let false_positive = !clean.is_empty();
        tp += usize::from(hit);
        fp += usize::from(false_positive);
        // Warm dictionaries once; measure the known-language engine without cache.
        let workload = format!("{bad} {good} ").repeat(12);
        let mut samples = Vec::with_capacity(ROUNDS);
        for _ in 0..ROUNDS {
            let start = Instant::now();
            black_box(checker.check_as(black_box(&workload), lang));
            samples.push(start.elapsed().as_secs_f64() * 1e6);
        }
        let (p50, p95, max) = percentiles(samples);
        black_box(checker.check(&workload, Some(lang)));
        let mut cached = Vec::with_capacity(ROUNDS);
        for _ in 0..ROUNDS {
            let start = Instant::now();
            black_box(checker.check(black_box(&workload), Some(lang)));
            cached.push(start.elapsed().as_secs_f64() * 1e6);
        }
        let (c50, c95, _) = percentiles(cached);
        println!(
            "{}\t{}\t{}\t{p50:.2}\t{p95:.2}\t{max:.2}\t{c50:.2}\t{c95:.2}",
            lang.code(),
            hit,
            false_positive
        );
        println!("NTS_METRIC\t{}.uncached_p50\tus\t{p50:.3}", lang.code());
        println!("NTS_METRIC\t{}.uncached_p95\tus\t{p95:.3}", lang.code());
        println!("NTS_METRIC\t{}.cached_p50\tus\t{c50:.3}", lang.code());
        println!("NTS_METRIC\t{}.cached_p95\tus\t{c95:.3}", lang.code());
    }
    let n = FIXTURES.len();
    println!(
        "Screening only: flagged {tp}/{n} intentionally faulty sentences; flagged {fp}/{n} clean sentences."
    );
    println!("These 40 synthetic sentences do not establish general grammar accuracy.");
    assert_eq!(tp, n, "quality screening: intentional errors missed");
    assert_eq!(fp, 0, "quality screening: clean controls flagged");
}
