//! Makes small, blurred or noisy pictures larger and clearer, on this computer.
//!
//! Real-ESRGAN by Xintao Wang and others (`realesr-general-x4v3`, BSD-3-Clause), the kind of
//! model that Upscayl uses. It is part of the app, so nothing is downloaded or sent anywhere.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use image::{Rgba, RgbaImage, imageops};
use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::TensorRef;

static MODEL: &[u8] = include_bytes!("../../assets/models/realesr-general-x4v3.onnx");
/// How much larger the model makes a picture.
const SCALE: u32 = 4;
/// The picture is done piece by piece. Each sees a bit of its neighbours, so that no seams show.
const PIECE: u32 = 160;
const AROUND: u32 = 20;
/// The longest side of the result. More does not show on a page and only costs memory.
pub const LONGEST: u32 = 4096;
/// From this size on a picture is clear enough for any page.
const LARGE: u32 = 2400;

/// How far the work is, and whether it should go on.
#[derive(Default)]
pub struct Watch {
    pub percent: AtomicU32,
    pub stop: AtomicBool,
}

fn session() -> Result<Session, String> {
    let env = fusion_ocr_backends::shared_env().map_err(|e| e.to_string())?;
    let e = |e: &dyn std::fmt::Display| format!("The picture model does not start: {e}");
    // One core stays free for whoever goes on writing.
    let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() - 1).clamp(1, 8));
    Session::builder(env)
        .map_err(|x| e(&x))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|x| e(&x))?
        .with_intra_threads(threads)
        .map_err(|x| e(&x))?
        .with_intra_op_spinning(false)
        .map_err(|x| e(&x))?
        .commit_from_memory(MODEL)
        .map_err(|x| e(&x))
}

/// The picture four times as large, or as large as [`LONGEST`] allows. PNG.
pub fn enhance(input: &[u8], watch: &Watch) -> Result<Vec<u8>, String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(input))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if w.max(h) > LARGE {
        return Err("This picture is already large enough to be sharp.".into());
    }
    if w.min(h) < 2 {
        return Err("This picture is too small.".into());
    }
    let picture = image::load_from_memory(input)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    let large = enlarge(&picture, watch)?;
    let mut out = std::io::Cursor::new(Vec::new());
    large
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn enlarge(from: &RgbaImage, watch: &Watch) -> Result<RgbaImage, String> {
    let (w, h) = from.dimensions();
    let factor = (LONGEST as f32 / w.max(h) as f32).min(SCALE as f32);
    let size = |n: u32| ((n as f32 * factor).round() as u32).max(1);
    let mut session = session()?;
    let mut out = RgbaImage::new(size(w), size(h));
    let pieces = w.div_ceil(PIECE) * h.div_ceil(PIECE);
    let mut done = 0;
    for y in (0..h).step_by(PIECE as usize) {
        for x in (0..w).step_by(PIECE as usize) {
            if watch.stop.load(Ordering::Relaxed) {
                return Err("Stopped.".into());
            }
            let (x0, y0) = (x.saturating_sub(AROUND), y.saturating_sub(AROUND));
            let x1 = (x + PIECE + AROUND).min(w);
            let y1 = (y + PIECE + AROUND).min(h);
            let part = imageops::crop_imm(from, x0, y0, x1 - x0, y1 - y0).to_image();
            let mut part = run(&mut session, &part)?;
            // Where this piece ends up. Every pixel of the result belongs to exactly one.
            let (ax, ay) = (size_at(x, factor), size_at(y, factor));
            let bx = size_at((x + PIECE).min(w), factor).min(out.width());
            let by = size_at((y + PIECE).min(h), factor).min(out.height());
            let shrink = factor / SCALE as f32;
            if shrink < 1.0 {
                let pw = (part.width() as f32 * shrink).round().max(1.0) as u32;
                let ph = (part.height() as f32 * shrink).round().max(1.0) as u32;
                part = imageops::resize(&part, pw, ph, imageops::FilterType::CatmullRom);
            }
            let (ox, oy) = (size_at(x0, factor), size_at(y0, factor));
            for ty in ay..by {
                for tx in ax..bx {
                    let px = (tx - ox).min(part.width() - 1);
                    let py = (ty - oy).min(part.height() - 1);
                    out.put_pixel(tx, ty, *part.get_pixel(px, py));
                }
            }
            done += 1;
            watch.percent.store(done * 100 / pieces, Ordering::Relaxed);
        }
    }
    // The model knows no transparency.
    if from.pixels().any(|p| p[3] < 255) {
        let mask = image::GrayImage::from_fn(w, h, |x, y| image::Luma([from.get_pixel(x, y)[3]]));
        let mask = imageops::resize(
            &mask,
            out.width(),
            out.height(),
            imageops::FilterType::CatmullRom,
        );
        for (p, m) in out.pixels_mut().zip(mask.pixels()) {
            p[3] = m[0];
        }
    }
    Ok(out)
}

fn size_at(n: u32, factor: f32) -> u32 {
    (n as f32 * factor).round() as u32
}

fn run(session: &mut Session, part: &RgbaImage) -> Result<RgbaImage, String> {
    let (w, h) = (part.width() as usize, part.height() as usize);
    let mut input = vec![0f32; 3 * w * h];
    for (i, p) in part.pixels().enumerate() {
        for c in 0..3 {
            input[c * w * h + i] = f32::from(p[c]) / 255.0;
        }
    }
    let fail = |e: ort::Error| format!("The picture model failed: {e}");
    let input = TensorRef::from_array_view(([1, 3, h, w], &input[..])).map_err(fail)?;
    let output = session.run(ort::inputs![input]).map_err(fail)?;
    let (shape, data) = output[0].try_extract_tensor::<f32>().map_err(fail)?;
    let (tw, th) = (w * SCALE as usize, h * SCALE as usize);
    if shape[..] != [1, 3, th as i64, tw as i64] {
        return Err("The picture model gave something else.".into());
    }
    Ok(RgbaImage::from_fn(tw as u32, th as u32, |x, y| {
        let i = y as usize * tw + x as usize;
        let c = |c: usize| (data[c * tw * th + i].clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba([c(0), c(1), c(2), 255])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A smooth picture with one sharp edge.
    fn picture(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let edge = if x * 2 > w { 200 } else { 60 };
            Rgba([edge, (x * 255 / w) as u8, (y * 255 / h) as u8, 255])
        })
    }

    #[test]
    fn a_picture_gets_larger_and_stays_itself() {
        let mut small = picture(190, 60);
        small.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let watch = Watch::default();
        let large = enlarge(&small, &watch).unwrap();
        assert_eq!(large.dimensions(), (760, 240));
        assert_eq!(watch.percent.load(Ordering::Relaxed), 100);
        assert!(large.get_pixel(0, 0)[3] < 40);
        let back = imageops::resize(&large, 190, 60, imageops::FilterType::Triangle);
        let mut off = 0u64;
        for (a, b) in small.pixels().zip(back.pixels()).skip(200) {
            off += (0..3).map(|c| u64::from(a[c].abs_diff(b[c]))).sum::<u64>();
        }
        let off = off as f64 / f64::from(190 * 60 * 3);
        assert!(off < 5.0, "{off}");
        // No seam where two pieces meet: the slope there is as gentle as elsewhere.
        for y in 40..200 {
            let step = large.get_pixel(639, y)[1].abs_diff(large.get_pixel(640, y)[1]);
            assert!(step < 8, "{step} at {y}");
        }
    }

    #[test]
    fn it_stops_when_told_and_refuses_large_pictures() {
        let watch = Watch::default();
        watch.stop.store(true, Ordering::Relaxed);
        assert!(enlarge(&picture(20, 20), &watch).is_err());
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::new(LARGE + 1, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        assert!(enhance(png.get_ref(), &Watch::default()).is_err());
        assert!(enhance(b"no picture", &Watch::default()).is_err());
    }
}
