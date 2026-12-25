//! Runs `Windows.Media.Ocr` itself (needs Windows and `--features winocr`).
#![cfg(all(windows, feature = "winocr"))]
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use fusion_ocr_backends::{Script, ScriptEngine, WindowsMediaOcrEngine};
use fusion_ocr_core::{ImageBuffer, PixelFormat};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_SINGLETHREADED};

/// A printed line, cut out of its picture.
fn line() -> ImageBuffer {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/printed_line.png");
    let page = image::open(p).unwrap().to_rgb8();
    let (w, h) = page.dimensions();
    let page = ImageBuffer::new(w, h, PixelFormat::Rgb8, page.into_raw()).unwrap();
    let inked = |y: u32| (0..w).any(|x| page.luma_at(x, y) < 128);
    let top = (0..h).find(|&y| inked(y)).unwrap();
    let bottom = (top..h).find(|&y| !inked(y)).unwrap();
    let from = top.saturating_sub(6);
    page.crop(0, from, w, bottom + 6 - from).unwrap()
}

/// An app's main thread belongs to a single-threaded apartment. Waiting there must not depend on
/// messages that the waiting thread would have to handle itself.
#[test]
fn reads_a_line_on_a_main_thread_without_freezing() {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.unwrap();
        let Some(engine) = WindowsMediaOcrEngine::discover().filter(|e| e.supports(Script::Latin))
        else {
            tx.send(None).unwrap();
            return;
        };
        let line = line();
        let out = engine
            .recognize_lines(&[&line, &line], Script::Latin)
            .unwrap();
        tx.send(Some(out)).unwrap();
    });
    let out = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("Windows OCR froze or failed");
    let Some(out) = out else {
        eprintln!("skipped: Windows has no OCR language for Latin script");
        return;
    };
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].text, out[1].text);
    eprintln!("read: {}", out[0].text);
    let words = out[0].text.split_whitespace().count();
    assert!(words >= 3, "{:?}", out[0].text);
    assert!(out[0]
        .chars
        .iter()
        .all(|c| (0.0..=1.0).contains(&c.u0) && c.u0 <= c.u1));
}
