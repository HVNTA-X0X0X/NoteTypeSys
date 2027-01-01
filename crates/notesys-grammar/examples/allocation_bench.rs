//! Separate allocation pass; do not compare its elapsed time with quality_bench.
#[path = "../../../scripts/perf_alloc.rs"]
mod perf_alloc;
use notesys_grammar::{Checker, Lang};
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: perf_alloc::Counter = perf_alloc::Counter;

fn main() {
    const N: usize = 1000;
    let text = "This is is a test. Access https://example.invalid/document. ".repeat(12);
    let mut checker = Checker::default();
    black_box(checker.check_as(&text, Lang::En));
    black_box(checker.check(&text, Some(Lang::En)));
    println!("workload\toperations\trequests\trequested_bytes");
    for (name, cached) in [("grammar_uncached", false), ("grammar_cached", true)] {
        let (_, stats) = perf_alloc::measure(|| {
            for _ in 0..N {
                if cached {
                    black_box(checker.check(black_box(&text), Some(Lang::En)));
                } else {
                    black_box(checker.check_as(black_box(&text), Lang::En));
                }
            }
        });
        println!("{name}\t{N}\t{}\t{}", stats.requests, stats.requested_bytes);
        println!(
            "NTS_METRIC\t{name}.requests_per_op\tcount\t{}",
            stats.requests as f64 / N as f64
        );
        println!(
            "NTS_METRIC\t{name}.bytes_per_op\tbytes\t{}",
            stats.requested_bytes as f64 / N as f64
        );
        if cached {
            assert_eq!(stats.requests, 0, "warm cache hit allocated");
        }
    }
}
