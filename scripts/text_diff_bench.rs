//! Standalone optimized comparison benchmark. Build against the same rustc_hash rlib for both versions.
//! rustc --edition=2024 -C opt-level=3 --extern rustc_hash=<path-to-rlib> scripts/text_diff_bench.rs -o diff_bench
#[path = "../src/engine/text_diff.rs"]
#[allow(dead_code)]
mod text_diff;
use std::{hint::black_box, time::Instant};
use text_diff::{Op, diff};

fn measure(name: &str, a: &[String], b: &[String], expected: usize) {
    const N: usize = 100;
    let ops = diff(a, b);
    assert_eq!(ops.iter().filter(|op| **op != Op::Equal).count(), expected);
    let (mut i, mut j) = (0, 0);
    for op in ops {
        match op {
            Op::Equal => {
                assert_eq!(a[i], b[j]);
                i += 1;
                j += 1;
            }
            Op::Delete => i += 1,
            Op::Insert => j += 1,
        }
    }
    assert_eq!((i, j), (a.len(), b.len()));
    let mut samples = Vec::with_capacity(N);
    for _ in 0..N {
        let start = Instant::now();
        black_box(diff(black_box(a), black_box(b)));
        samples.push(start.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name}: p50 {:.4} ms, p95 {:.4} ms, max {:.4} ms",
        samples[N / 2],
        samples[N * 95 / 100],
        samples[N - 1]
    );
    println!("NTS_METRIC\t{name}.p50\tms\t{:.6}", samples[N / 2]);
    println!("NTS_METRIC\t{name}.p95\tms\t{:.6}", samples[N * 95 / 100]);
}
fn main() {
    let old: Vec<_> = (0..20_000)
        .map(|i| format!("Synthetic line {i}: a long paragraph."))
        .collect();
    let unchanged = old.clone();
    measure("equal_20k", &old, &unchanged, 0);
    let mut mid = old.clone();
    mid[10_000] = "Changed middle line".into();
    measure("one_edit_20k", &old, &mid, 2);
    let mut inserted = old.clone();
    inserted.insert(0, "A new first line".into());
    measure("insert_first_20k", &old, &inserted, 1);
    let mut scattered = old.clone();
    for i in [100, 5000, 12_000, 19_000] {
        scattered[i] = format!("Changed line {i}");
    }
    measure("scattered_20k", &old, &scattered, 8);
}
