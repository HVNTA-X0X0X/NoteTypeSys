//! What can be saved from a section that cannot be read: its bytes are searched for text and pictures.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::model::document::{Page, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{PageImage, RgbaColor, TextBox};

/// Pages with the text and pictures found in `blob`, under the name of the section.
pub fn pages(blob: &[u8], name: Option<&str>, files: &mut BTreeMap<String, Vec<u8>>) -> Vec<Page> {
    let mut pages = Vec::new();
    let texts = extract_onenote_text_blocks(blob);
    let images = extract_embedded_images(blob);

    let mut page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
    let mut cursor_y = 18.0_f32;

    if let Some(name) = name {
        page.text_boxes.push(TextBox {
            id: Uuid::new_v4(),
            x: 16.0,
            y: cursor_y,
            width: 178.0,
            height: 12.0,
            text: name.to_owned(),
            font_size_pt: 16.0,
            color: RgbaColor::rgb(119, 25, 170),
            bold: true,
            ..Default::default()
        });
        cursor_y += 14.0;
    }

    for chunk in texts {
        if cursor_y > 265.0 {
            pages.push(page);
            page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
            cursor_y = 18.0;
        }
        let lines = (chunk.chars().count() / 68).max(1) + chunk.matches('\n').count();
        let h = (lines as f32 * 5.8 + 4.0).clamp(10.0, 120.0);
        page.text_boxes.push(TextBox {
            id: Uuid::new_v4(),
            x: 16.0,
            y: cursor_y,
            width: 178.0,
            height: h,
            text: chunk,
            font_size_pt: 11.5,
            color: RgbaColor::rgb(28, 30, 36),
            ..Default::default()
        });
        cursor_y += h + 4.0;
    }

    for (ext, bytes) in images {
        if cursor_y > 220.0 {
            pages.push(page);
            page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
            cursor_y = 18.0;
        }
        let key = format!("onenote_img_{}.{ext}", Uuid::new_v4());
        let (iw, ih) = image::load_from_memory(&bytes)
            .map(|im| (im.width() as f32, im.height() as f32))
            .unwrap_or((120.0, 80.0));
        let target_w = 140.0_f32.min(iw.max(24.0));
        let target_h = (target_w * (ih / iw.max(1.0))).clamp(20.0, 110.0);
        files.insert(key.clone(), bytes);
        page.images.push(PageImage {
            id: Uuid::new_v4(),
            asset_name: key,
            x: 16.0,
            y: cursor_y,
            width: target_w,
            height: target_h,
            ..Default::default()
        });
        cursor_y += target_h + 6.0;
    }
    pages.push(page);
    pages
}

fn extract_onenote_text_blocks(blob: &[u8]) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut seen = rustc_hash::FxHashSet::default();
    let mut i = 0usize;
    let n = blob.len();

    while i + 1 < n {
        let mut units: Vec<u16> = Vec::new();
        let mut j = i;
        while j + 1 < n {
            let u = u16::from_le_bytes([blob[j], blob[j + 1]]);
            let printable = (0x0020..=0x007E).contains(&u)
                || matches!(u, 0x0009 | 0x000A | 0x000D)
                || (0x00A0..=0x024F).contains(&u)
                || (0x2010..=0x2026).contains(&u);
            if printable {
                units.push(u);
                j += 2;
            } else {
                break;
            }
        }
        if units.len() >= 4 {
            let s = String::from_utf16_lossy(&units)
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            let trimmed = s.trim();
            let alpha_count = trimmed.chars().filter(|c| c.is_alphanumeric()).count();
            let is_metadata = trimmed.starts_with("Calibri")
                || trimmed.starts_with("Segoe UI")
                || trimmed.starts_with("urn:")
                || trimmed.starts_with("http://schemas.");
            if alpha_count >= 3 && !is_metadata && seen.insert(trimmed.to_owned()) {
                blocks.push(trimmed.to_owned());
                if blocks.len() >= 256 {
                    break;
                }
            }
            i = j.max(i + 2);
        } else {
            i += 2;
        }
    }
    blocks
}

fn extract_embedded_images(blob: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    const PNG_SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const PNG_IEND: &[u8] = b"IEND\xAE\x42\x60\x82";
    // Once no end is found, there is none further on either: looking again would take forever.
    let (mut png_ends, mut jpeg_ends) = (true, true);

    while i + 16 < blob.len() && out.len() < 32 {
        if png_ends && blob[i..].starts_with(PNG_SIG) {
            if let Some(end_rel) = blob[i..]
                .windows(PNG_IEND.len())
                .position(|w| w == PNG_IEND)
            {
                let end = i + end_rel + PNG_IEND.len();
                if end - i <= 12 * 1024 * 1024 {
                    out.push(("png", blob[i..end].to_vec()));
                }
                i = end;
                continue;
            }
            png_ends = false;
        } else if jpeg_ends && blob[i..].starts_with(&[0xFF, 0xD8, 0xFF]) {
            let Some(eoi_rel) = blob[i + 3..].windows(2).position(|w| w == [0xFF, 0xD9]) else {
                jpeg_ends = false;
                continue;
            };
            let end = i + 3 + eoi_rel + 2;
            if end - i >= 256 && end - i <= 12 * 1024 * 1024 {
                out.push(("jpg", blob[i..end].to_vec()));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}
