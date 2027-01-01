//! User-facing scan straightening (deskew) tool for PDFs using `fusion_ocr_preprocess::deskew`.

use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use fusion_ocr_core::{ImageBuffer, PixelFormat};
use fusion_ocr_preprocess::deskew::{estimate_text_angle, rotate_expand};
use hayro::hayro_syntax::Pdf;
use lopdf::{Dictionary, Stream, dictionary};

use super::pdf_files::{Source, save};
use super::pdf_io::render_open_page;
use super::pdf_searchable::Progress;

const DESKEW_RENDER_WIDTH: u32 = 1600;
const MIN_STRAIGHTEN_DEG: f32 = 0.35;

/// Result of straightening skewed scanned pages in a PDF.
pub struct DeskewReport {
    pub pdf_bytes: Vec<u8>,
    pub pages_straightened: usize,
    #[cfg(test)]
    pub angles_deg: Vec<f32>,
}

fn rgb_to_bin_gray(rgb: &image::RgbImage) -> ImageBuffer {
    let (w, h) = rgb.dimensions();
    let mut sum = 0u64;
    let total = (w as usize) * (h as usize);
    let mut luma = Vec::with_capacity(total);
    for px in rgb.as_raw().as_chunks::<3>().0 {
        let g =
            ((u32::from(px[0]) * 77 + u32::from(px[1]) * 150 + u32::from(px[2]) * 29) >> 8) as u8;
        sum += u64::from(g);
        luma.push(g);
    }
    let mean = if total > 0 {
        (sum / total as u64) as u8
    } else {
        128
    };
    // Dark text pixels sit well below the page mean (typically paper-white background).
    let thresh = mean.saturating_sub(25).clamp(40, 210);
    for g in &mut luma {
        *g = if *g < thresh { 0 } else { 255 };
    }
    ImageBuffer::new(w, h, PixelFormat::Gray8, luma).expect("luma buffer matches dims")
}

fn flate_bytes(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

/// Detect and straighten skewed scanned PDF pages over `[-max_angle_deg, +max_angle_deg]`.
/// Pages with detected skew smaller than `0.35°` are left untouched.
pub fn straighten_pdf_scans(
    source: &Source,
    progress: &Progress,
    max_angle_deg: f32,
) -> Result<DeskewReport, String> {
    let max_abs = max_angle_deg.clamp(2.0, 20.0);
    let mut doc = source.copy();
    let pdf = Pdf::new(Arc::new(save(&mut doc)?)).map_err(|_| "The PDF cannot be drawn")?;
    let total = source.page_count();
    progress.total.store(total, Ordering::Relaxed);
    #[cfg(test)]
    let mut angles_deg = Vec::with_capacity(total);
    let mut pages_straightened = 0usize;

    for (i, &page_id) in source.pages.iter().enumerate() {
        progress.done.store(i, Ordering::Relaxed);
        progress.go_on()?;
        let page = pdf.pages().get(i).ok_or("A page is missing")?;
        let (page_w, page_h) = page.render_dimensions();
        let rgb = render_open_page(page, i, DESKEW_RENDER_WIDTH)?;
        let bin = rgb_to_bin_gray(&rgb);
        let angle = estimate_text_angle(&bin, max_abs);
        #[cfg(test)]
        angles_deg.push(angle);
        if angle.abs() < MIN_STRAIGHTEN_DEG {
            continue;
        }
        let rgb_buf =
            ImageBuffer::new(rgb.width(), rgb.height(), PixelFormat::Rgb8, rgb.into_raw())
                .map_err(|e| e.to_string())?;
        let (rotated, _) = rotate_expand(&rgb_buf, -angle).map_err(|e| e.to_string())?;
        let payload = flate_bytes(&rotated.data)?;
        let img_dict = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(rotated.width),
            "Height" => i64::from(rotated.height),
            "BitsPerComponent" => 8_i64,
            "ColorSpace" => "DeviceRGB",
            "Filter" => "FlateDecode",
        };
        let mut img_stream = Stream::new(img_dict, payload);
        img_stream.allows_compression = false;
        let img_id = doc.add_object(img_stream);

        let scale = (page_w / rotated.width as f32).min(page_h / rotated.height as f32);
        let draw_w = rotated.width as f32 * scale;
        let draw_h = rotated.height as f32 * scale;
        let dx = (page_w - draw_w) * 0.5;
        let dy = (page_h - draw_h) * 0.5;
        let ops = format!("q {draw_w:.2} 0 0 {draw_h:.2} {dx:.2} {dy:.2} cm /DeskewIm Do Q\n");
        let content_id = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.set("Contents", content_id);
            page_dict.set(
                "Resources",
                dictionary! { "XObject" => dictionary! { "DeskewIm" => img_id } },
            );
            page_dict.set("Rotate", 0_i64);
            page_dict.set(
                "MediaBox",
                vec![0.0_f32.into(), 0.0_f32.into(), page_w.into(), page_h.into()],
            );
            page_dict.remove(b"CropBox");
        }
        pages_straightened += 1;
    }

    progress.go_on()?;
    Ok(DeskewReport {
        pdf_bytes: save(&mut doc)?,
        pages_straightened,
        #[cfg(test)]
        angles_deg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::pdf_files::pdf_from_image;
    use fusion_ocr_preprocess::deskew::rotate_gray;

    fn make_skewed_pdf(angle_deg: f32) -> Source {
        let (w, h) = (480u32, 320u32);
        let mut data = vec![255u8; (w * h) as usize];
        for row_base in [60u32, 110, 160, 210, 260] {
            for x in 40..440 {
                for dy in 0..8 {
                    data[((row_base + dy) * w + x) as usize] = 0;
                }
            }
        }
        let straight = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let skewed = rotate_gray(&straight, angle_deg, 255).unwrap();
        let png = {
            let img = image::GrayImage::from_raw(w, h, skewed.data).unwrap();
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
            buf.into_inner()
        };
        let bytes = pdf_from_image("skewed.png", &png).unwrap();
        Source::open("skewed.pdf", bytes).unwrap()
    }

    #[test]
    fn straighten_pdf_scans_reduces_skew_close_to_zero() {
        let src = make_skewed_pdf(6.0);
        let progress = Progress::default();
        let report = straighten_pdf_scans(&src, &progress, 12.0).unwrap();
        assert_eq!(report.pages_straightened, 1);
        assert!(
            (report.angles_deg[0] - 6.0).abs() <= 1.5,
            "detected {:?}",
            report.angles_deg
        );
        let out_pdf = Pdf::new(Arc::new(report.pdf_bytes)).unwrap();
        let rendered = render_open_page(&out_pdf.pages()[0], 0, 800).unwrap();
        let residual = estimate_text_angle(&rgb_to_bin_gray(&rendered), 12.0);
        assert!(residual.abs() <= 1.5, "residual skew {residual} deg");
    }

    #[test]
    fn straighten_pdf_scans_respects_stop_flag() {
        let src = make_skewed_pdf(6.0);
        let progress = Progress::default();
        progress.stop.store(true, Ordering::Relaxed);
        let err = straighten_pdf_scans(&src, &progress, 12.0)
            .err()
            .expect("stopped deskew must return Err");
        assert!(err.starts_with("Stopped"), "{err}");
    }
}
