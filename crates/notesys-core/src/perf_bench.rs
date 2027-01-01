//! CPU-side engine baseline, deliberately ignored in normal correctness runs.
//! cargo test -p notesys-core --release perf_baseline -- --ignored --nocapture
use crate::engine::{pdf_io, text_diff};
use crate::model::{
    archive::{NotebookAssets, decode_notesysnote, encode_notesysnote},
    document::{CoverStyle, Notebook, Page, PaperSize, PaperTemplate, PaperTheme},
    ink::{PenTool, RgbaColor, Stroke, StrokeSample, TextBox},
};
use std::{hint::black_box, time::Instant};

fn measure<T>(name: &str, count: usize, mut work: impl FnMut() -> T) {
    black_box(work()); // warm-up
    let mut times = Vec::with_capacity(count);
    for _ in 0..count {
        let start = Instant::now();
        black_box(work());
        times.push(start.elapsed().as_secs_f64() * 1000.);
    }
    times.sort_by(f64::total_cmp);
    println!("NTS_METRIC\t{name}.p50\tms\t{:.6}", times[count / 2]);
    println!(
        "NTS_METRIC\t{name}.p95\tms\t{:.6}",
        times[(count * 95 / 100).min(count - 1)]
    );
    println!(
        "{name}\t{count}\t{:.3}\t{:.3}\t{:.3}",
        times[count / 2],
        times[(count * 95 / 100).min(count - 1)],
        times[count - 1]
    );
}

fn fixture() -> Notebook {
    let mut nb = Notebook::new(
        "Performance baseline",
        None,
        CoverStyle::Navy,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    nb.pages.clear();
    for index in 0..12 {
        let mut page = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
        for stroke in 0..100 {
            let samples = (0..48)
                .map(|point| StrokeSample {
                    x: 10. + (point as f32) * 3.0,
                    y: 20. + (stroke % 80) as f32 * 2.5 + (point as f32 * 0.2).sin(),
                    pressure: 0.65,
                    tilt_x: 0.,
                    tilt_y: 0.,
                    twist: 0.,
                    timestamp_ms: point * 8,
                })
                .collect();
            page.strokes.push(Stroke::new(
                PenTool::BallpointPen,
                RgbaColor::rgb(20, 35, 50),
                0.7,
                samples,
            ));
        }
        page.text_boxes.push(TextBox {
            x: 18.,
            y: 10.,
            width: 170.,
            height: 18.,
            text: format!("Deterministic synthetic notebook, page {}", index + 1),
            ..Default::default()
        });
        nb.pages.push(page);
    }
    nb
}

#[test]
#[ignore = "explicit performance baseline"]
fn perf_baseline() {
    let nb = fixture();
    let assets = NotebookAssets::default();
    let encoded = encode_notesysnote(&nb, &assets).unwrap();
    let (decoded, _) = decode_notesysnote(&encoded).unwrap();
    assert_fidelity(&nb, &decoded);
    assert_eq!(decoded.pages.len(), 12);
    assert_eq!(
        decoded.pages.iter().map(|p| p.strokes.len()).sum::<usize>(),
        1200
    );
    println!("workload: 12 A4 pages, 1200 strokes, 57600 samples, 12 text boxes");
    println!("archive_bytes: {}", encoded.len());
    println!("engine\truns\tp50_ms\tp95_ms\tmax_ms");
    measure("archive_encode", 20, || {
        encode_notesysnote(black_box(&nb), &assets).unwrap()
    });
    measure("archive_decode", 20, || {
        decode_notesysnote(black_box(&encoded)).unwrap()
    });
    let layers = pdf_io::ExportLayers::default();
    measure("pdf_export_3_pages", 20, || {
        pdf_io::export_pdf_layers_to_bytes(&nb, &assets, &[0, 1, 2], layers).unwrap()
    });
    measure("pdf_render_1024px", 20, || {
        pdf_io::render_page_rgb(&nb, &assets, 0, 1024, layers).unwrap()
    });
    let before: Vec<_> = (0..2000).map(|i| format!("Synthetic line {i}")).collect();
    let mut after = before.clone();
    for i in (10..1950).step_by(43) {
        after[i] = format!("Edited line {i}");
    }
    measure("text_diff_2000_lines", 100, || {
        text_diff::diff(black_box(&before), black_box(&after))
    });
}

fn assert_fidelity(expected: &Notebook, actual: &Notebook) {
    assert_eq!(expected.id, actual.id);
    assert_eq!(expected.title, actual.title);
    assert_eq!(expected.pages.len(), actual.pages.len());
    for (a, b) in expected.pages.iter().zip(&actual.pages) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.text_boxes, b.text_boxes);
        assert_eq!(a.strokes.len(), b.strokes.len());
        for (left, right) in a.strokes.iter().zip(&b.strokes) {
            assert_eq!(left.id, right.id);
            assert_eq!(left.tool, right.tool);
            assert_eq!(left.color, right.color);
            assert_eq!(left.samples.len(), right.samples.len());
            for (x, y) in left.samples.iter().zip(right.samples.iter()) {
                assert_eq!(x.timestamp_ms, y.timestamp_ms);
                // Compact ink's documented 1/128mm position and 4096 pressure precision.
                assert!((x.x - y.x).abs() <= 1.0 / 128.0);
                assert!((x.y - y.y).abs() <= 1.0 / 128.0);
                assert!((x.pressure - y.pressure).abs() <= 1.0 / 4095.0);
            }
        }
    }
}

#[test]
fn repeated_archive_saves_recover_from_partial_write_and_reject_corruption() {
    use crate::model::archive::{
        INJECT_FAILURE, load_notes_archive, save_notes_archive, save_notes_archive_incremental,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stress.notesysnote");
    let mut nb = fixture();
    nb.pages.truncate(3);
    for p in &mut nb.pages {
        p.strokes.truncate(5);
    }
    let assets = NotebookAssets::default();
    save_notes_archive(&path, &nb, &assets).unwrap();
    for i in 0..8 {
        let old_bytes = std::fs::read(&path).unwrap();
        let before = nb.clone();
        nb.pages[i % 3].text_boxes[0].text = format!("Revision {i}: العربية Ελληνικά हिन्दी 中文");
        INJECT_FAILURE.lock().unwrap().insert(path.clone());
        let failed = save_notes_archive_incremental(&path, &nb, &assets.files, Some(&assets.files));
        INJECT_FAILURE.lock().unwrap().remove(&path);
        assert!(failed.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), old_bytes);
        assert_fidelity(&before, &load_notes_archive(&path).unwrap().0);
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "temporary file leaked"
        );
        save_notes_archive_incremental(&path, &nb, &assets.files, Some(&assets.files)).unwrap();
        assert_fidelity(&nb, &load_notes_archive(&path).unwrap().0);
    }
    let bytes = std::fs::read(&path).unwrap();
    for cut in [0, 7, 12, bytes.len() / 2, bytes.len() - 1] {
        assert!(
            decode_notesysnote(&bytes[..cut]).is_err(),
            "truncation {cut}"
        );
    }
    for bit in 0..24 {
        let mut corrupt = bytes.clone();
        let offset = bit * (corrupt.len() - 1) / 23;
        corrupt[offset] ^= 1 << (bit % 8);
        assert!(
            decode_notesysnote(&corrupt).is_err(),
            "corruption at {offset}"
        );
    }
    assert_fidelity(&nb, &decode_notesysnote(&bytes).unwrap().0);
}

#[cfg(feature = "perf-alloc")]
#[path = "../../../scripts/perf_alloc.rs"]
mod alloc;
#[cfg(feature = "perf-alloc")]
#[global_allocator]
static ALLOCATOR: alloc::Counter = alloc::Counter;

#[cfg(feature = "perf-alloc")]
#[test]
#[ignore = "run separately from uninstrumented latency benchmarks"]
fn perf_allocations() {
    const N: usize = 10;
    let nb = fixture();
    let assets = NotebookAssets::default();
    let encoded = encode_notesysnote(&nb, &assets).unwrap();
    let layers = pdf_io::ExportLayers::default();
    fn count<T>(name: &str, mut work: impl FnMut() -> T) {
        black_box(work());
        let (_, stats) = alloc::measure(|| {
            for _ in 0..N {
                black_box(work());
            }
        });
        println!(
            "NTS_METRIC\t{name}.requests_per_op\tcount\t{}",
            stats.requests as f64 / N as f64
        );
        println!(
            "NTS_METRIC\t{name}.bytes_per_op\tbytes\t{}",
            stats.requested_bytes as f64 / N as f64
        );
    }
    println!("Current-thread allocation requests only; Rayon worker allocations are not counted.");
    count("archive_encode", || {
        encode_notesysnote(&nb, &assets).unwrap()
    });
    count("archive_decode", || decode_notesysnote(&encoded).unwrap());
    count("pdf_export_3_pages", || {
        pdf_io::export_pdf_layers_to_bytes(&nb, &assets, &[0, 1, 2], layers).unwrap()
    });
    count("pdf_render_1024px", || {
        pdf_io::render_page_rgb(&nb, &assets, 0, 1024, layers).unwrap()
    });
}
