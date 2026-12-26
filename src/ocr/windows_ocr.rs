//! The reader that Windows 10 and 11 have built in. It needs no download.

use image::{DynamicImage, GenericImageView};

/// A line of text and where it is, as left, top, right and bottom in pixels.
pub struct Line {
    pub text: String,
    pub area: [f32; 4],
}

/// Reads `image`. `tag` is a language such as "de-DE"; if Windows lacks it, the user's own are used.
pub fn read(image: &DynamicImage, tag: &str) -> Result<Vec<Line>, String> {
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    use windows::core::HSTRING;

    crate::engine::com::keep();
    // SAFETY: Balanced per-call WinRT multithreaded apartment init/uninit on worker thread.
    let init_hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let need_uninit = init_hr.is_ok();

    let run = || -> windows::core::Result<Vec<Line>> {
        let max_dim = OcrEngine::MaxImageDimension()?.max(512);
        let (orig_w, orig_h) = image.dimensions();
        let scale = if orig_w.max(orig_h) > max_dim {
            max_dim as f32 / orig_w.max(orig_h) as f32
        } else {
            1.0
        };
        let work_img = if scale < 0.999 {
            image.resize(
                ((orig_w as f32 * scale).round() as u32).max(1),
                ((orig_h as f32 * scale).round() as u32).max(1),
                image::imageops::FilterType::Triangle,
            )
        } else {
            image.clone()
        };
        let mut rgba = work_img.to_rgba8();
        let (bw, bh) = rgba.dimensions();
        // Convert RGBA -> BGRA premultiplied in-place for `BitmapPixelFormat::Bgra8`.
        for px in rgba.pixels_mut() {
            px.0.swap(0, 2);
        }
        let writer = DataWriter::new()?;
        writer.WriteBytes(rgba.as_raw())?;
        let ibuf = writer.DetachBuffer()?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            bw as i32,
            bh as i32,
            BitmapAlphaMode::Premultiplied,
        )?;

        let engine = if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag))
            && OcrEngine::IsLanguageSupported(&lang).unwrap_or(false)
        {
            OcrEngine::TryCreateFromLanguage(&lang)?
        } else {
            OcrEngine::TryCreateFromUserProfileLanguages()?
        };

        let result = engine.RecognizeAsync(&bitmap)?.get()?;
        let win_lines = result.Lines()?;
        let inv_scale = if scale > 0.0 { 1.0 / scale } else { 1.0 };
        let mut out = Vec::with_capacity(win_lines.Size()? as usize);

        for i in 0..win_lines.Size()? {
            let line = win_lines.GetAt(i)?;
            let text = line.Text()?.to_string_lossy();
            if text.trim().is_empty() {
                continue;
            }
            let words = line.Words()?;
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for j in 0..words.Size()? {
                let r = words.GetAt(j)?.BoundingRect()?;
                min_x = min_x.min(r.X);
                min_y = min_y.min(r.Y);
                max_x = max_x.max(r.X + r.Width);
                max_y = max_y.max(r.Y + r.Height);
            }
            if !min_x.is_finite() || max_x <= min_x || max_y <= min_y {
                continue;
            }
            let x1 = min_x * inv_scale;
            let y1 = min_y * inv_scale;
            let x2 = max_x * inv_scale;
            let y2 = max_y * inv_scale;
            out.push(Line {
                text,
                area: [x1, y1, x2, y2],
            });
        }
        Ok(out)
    };

    let res = run().map_err(|e| format!("Windows.Media.Ocr failed: {e}"));
    if need_uninit {
        // SAFETY: Paired with successful `RoInitialize` above.
        unsafe { RoUninitialize() };
    }
    res
}
