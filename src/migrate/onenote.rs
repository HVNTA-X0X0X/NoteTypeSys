//! Pure-Rust Microsoft OneNote (`.one` / `.onepkg`) Migration Importer.

use std::io::Read;
use std::path::Path;

use uuid::Uuid;

use crate::model::archive::NotebookAssets;
use crate::model::document::{CoverStyle, Notebook, Page, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{PageImage, RgbaColor, TextBox};

const ONENOTE_GUID_HEADER: [u8; 16] = [
    0xE4, 0x52, 0x5C, 0x7B, 0x8C, 0xD8, 0xA7, 0x4D, 0xAE, 0xB1, 0x53, 0x78, 0xD0, 0x29, 0x96, 0xD3,
];

#[derive(Debug)]
pub struct OneNoteConversion {
    pub notebook: Notebook,
    pub assets: NotebookAssets,
    pub warnings: Vec<String>,
}

pub fn convert(src: &Path, title: &str) -> Result<OneNoteConversion, String> {
    let raw = std::fs::read(src).map_err(|e| format!("Read OneNote file: {e}"))?;
    if raw.is_empty() {
        return Err("OneNote file is empty".to_owned());
    }
    convert_bytes(&raw, title)
}

pub fn convert_bytes(raw: &[u8], title: &str) -> Result<OneNoteConversion, String> {
    let mut warnings = Vec::new();
    let mut section_blobs: Vec<(String, Vec<u8>)> = Vec::new();

    if raw.starts_with(b"PK\x03\x04") {
        let cursor = std::io::Cursor::new(raw);
        if let Ok(mut zip) = zip::ZipArchive::new(cursor) {
            for i in 0..zip.len() {
                if let Ok(entry) = zip.by_index(i) {
                    let name = crate::model::zip_names::text(entry.name(), entry.name_raw());
                    if name.to_ascii_lowercase().ends_with(".one") {
                        let mut buf = Vec::new();
                        if entry.take(64 * 1024 * 1024).read_to_end(&mut buf).is_ok() {
                            section_blobs.push((name, buf));
                        }
                    }
                }
            }
        }
    }

    if section_blobs.is_empty() {
        if raw.len() >= 16 && raw[..16] != ONENOTE_GUID_HEADER && !raw.starts_with(b"MSCF") {
            warnings.push(
                "OneNote section header GUID did not match standard MS-ONESTORE; ran heuristic text/image recovery."
                    .to_owned(),
            );
        }
        section_blobs.push((title.to_owned(), raw.to_vec()));
    }

    let mut nb = Notebook::new(
        title.to_owned(),
        None,
        CoverStyle::Custom {
            background: RgbaColor::rgb(119, 25, 170),
            accent: RgbaColor::rgb(160, 72, 210),
        },
        PaperSize::A4,
        PaperTemplate::RuledNarrow,
        PaperTheme::White,
    );
    nb.pages.clear();
    let mut assets = NotebookAssets::default();

    for (sec_name, blob) in &section_blobs {
        let texts = extract_onenote_text_blocks(blob);
        let images = extract_embedded_images(blob);

        let mut page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
        let mut cursor_y = 18.0_f32;

        if section_blobs.len() > 1 {
            let clean_sec = Path::new(sec_name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| sec_name.clone());
            page.text_boxes.push(TextBox {
                id: Uuid::new_v4(),
                x: 16.0,
                y: cursor_y,
                width: 178.0,
                height: 12.0,
                text: clean_sec,
                font_size_pt: 16.0,
                color: RgbaColor::rgb(119, 25, 170),
                bold: true,
                ..Default::default()
            });
            cursor_y += 14.0;
        }

        for chunk in texts {
            if cursor_y > 265.0 {
                nb.pages.push(page);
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
                nb.pages.push(page);
                page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
                cursor_y = 18.0;
            }
            let key = format!("onenote_img_{}.{ext}", Uuid::new_v4());
            let (iw, ih) = image::load_from_memory(&bytes)
                .map(|im| (im.width() as f32, im.height() as f32))
                .unwrap_or((120.0, 80.0));
            let target_w = 140.0_f32.min(iw.max(24.0));
            let target_h = (target_w * (ih / iw.max(1.0))).clamp(20.0, 110.0);
            assets.files.insert(key.clone(), bytes);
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

        nb.pages.push(page);
    }

    if nb.pages.is_empty() {
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::RuledNarrow,
            PaperTheme::White,
        ));
    }

    Ok(OneNoteConversion {
        notebook: nb,
        assets,
        warnings,
    })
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

    while i + 16 < blob.len() && out.len() < 32 {
        if blob[i..].starts_with(PNG_SIG) {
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
        } else if blob[i..].starts_with(&[0xFF, 0xD8, 0xFF])
            && let Some(eoi_rel) = blob[i + 3..].windows(2).position(|w| w == [0xFF, 0xD9])
        {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_utf16le_notes_from_onenote_section_bytes() {
        let mut data = ONENOTE_GUID_HEADER.to_vec();
        data.extend_from_slice(&[0u8; 8]);
        for u in "Organic Chemistry Lecture 4".encode_utf16() {
            data.extend_from_slice(&u.to_le_bytes());
        }
        data.extend_from_slice(&[0, 0, 0, 0]);
        let conv = convert_bytes(&data, "Chem Section").unwrap();
        assert_eq!(conv.notebook.pages.len(), 1);
        assert!(
            conv.notebook.pages[0]
                .text_boxes
                .iter()
                .any(|tb| tb.text.contains("Organic Chemistry"))
        );
    }
}
