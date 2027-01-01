#[path = "pdf_io/annotations.rs"]
mod annotations;
#[path = "pdf_io/draw.rs"]
mod draw;
#[path = "pdf_io/edits.rs"]
mod edits;
pub(super) use draw::{UNICODE_FONT, add_unicode_font};
#[path = "pdf_io/import.rs"]
mod import;
#[path = "pdf_io/ink.rs"]
mod ink;

#[cfg(test)]
pub(crate) use draw::save_linked_pdf_incremental_checked;
use draw::*;
pub(crate) use import::*;

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};

use crate::model::archive::NotebookAssets;
use crate::model::document::{
    CoverStyle, Notebook, OutlineItem, Page, PaperSize, PaperTemplate, PaperTheme, PdfLink,
    PdfTextSpan,
};
use crate::model::ink::{Aabb, PenTool, RgbaColor, Stroke, TextBox, VectorShape};

pub(super) const PT_PER_MM: f32 = 72.0 / 25.4;
const MM_PER_PT: f32 = 25.4 / 72.0;

fn sheet_turn(page: &Page) -> Option<[f32; 6]> {
    let (w0, h0) = (page.width_mm * PT_PER_MM, page.height_mm * PT_PER_MM);
    match page.rotation_deg % 360 {
        90 => Some([0.0, -1.0, 1.0, 0.0, 0.0, w0]),
        180 => Some([-1.0, 0.0, 0.0, -1.0, w0, h0]),
        270 => Some([0.0, 1.0, -1.0, 0.0, h0, 0.0]),
        _ => None,
    }
}

/// Import a PDF document from disk, preserving native page dimensions, text layers,
/// nested PDF bookmarks (Outline), and interactive page-to-page `/Link` annotations.
pub fn import_pdf_file(
    path: &Path,
    folder_id: Option<uuid::Uuid>,
    workspace: String,
) -> Result<(Notebook, NotebookAssets), String> {
    import_pdf_file_with_progress(path, folder_id, workspace, |_, _| {})
}

/// Export selected pages of a notebook to a standard, watermark-free **Vector PDF**.
/// Every stroke is emitted as smooth cubic Bezier PDF curves (`c` operator), preserving infinite sharpness.
pub fn export_notebook_to_pdf(
    path: &Path,
    nb: &Notebook,
    assets: &NotebookAssets,
    page_indices: &[usize],
) -> Result<(), String> {
    export_pdf_layers(path, nb, assets, page_indices, ExportLayers::default())
}

/// How hard embedded pictures are squeezed when exporting a PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfQuality {
    /// Pictures are stored as they are (lossless).
    Original,
    /// Long edge at most 2000 px, JPEG 82: a big saving, no visible change on a tablet.
    #[default]
    Balanced,
    /// Long edge at most 1200 px, JPEG 62: the smallest file, for e-mail and uploads.
    Small,
}

impl PdfQuality {
    /// (longest picture edge in px, JPEG quality); `None` keeps pictures lossless.
    fn limits(self) -> Option<(u32, u8)> {
        match self {
            Self::Original => None,
            Self::Balanced => Some((2000, 82)),
            Self::Small => Some((1200, 62)),
        }
    }
}

/// Shrink and re-encode one picture for the chosen quality. Returns `(width, height, rgb, jpeg)`:
/// `jpeg` is `Some` when the pixels were compressed to JPEG (only for pictures without transparency).
pub fn squeeze_image(
    rgba: image::RgbaImage,
    quality: PdfQuality,
) -> (u32, u32, image::RgbaImage, Option<Vec<u8>>) {
    let Some((max_edge, q)) = quality.limits() else {
        let (w, h) = rgba.dimensions();
        return (w, h, rgba, None);
    };
    let (w, h) = rgba.dimensions();
    let rgba = if w.max(h) > max_edge {
        let k = max_edge as f32 / w.max(h) as f32;
        image::imageops::resize(
            &rgba,
            ((w as f32 * k).round() as u32).max(1),
            ((h as f32 * k).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        rgba
    };
    let (w, h) = rgba.dimensions();
    let raw = rgba.as_raw();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in raw.as_chunks::<4>().0 {
        if px[3] < 255 {
            return (w, h, rgba, None);
        }
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
    match image::ImageEncoder::write_image(enc, &rgb, w, h, image::ExtendedColorType::Rgb8) {
        Ok(()) => (w, h, rgba, Some(out)),
        Err(_) => (w, h, rgba, None),
    }
}

fn flate_compress(raw: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw).ok()?;
    enc.finish().ok()
}

/// Checks if raw image bytes are already a baseline 8-bit 3-component RGB JPEG within limits.
fn baseline_rgb_jpeg_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 16 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            return None;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        if marker == 0xC0 && seg_len >= 8 {
            let precision = bytes[i + 2];
            let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let comps = bytes[i + 7];
            if precision == 8 && comps == 3 && w > 0 && h > 0 {
                return Some((w, h));
            }
            return None;
        }
        if (0xC1..=0xC3).contains(&marker) || (0xC5..=0xCF).contains(&marker) {
            return None;
        }
        i += seg_len;
    }
    None
}

fn content_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportLayers {
    pub background: bool,
    pub annotations: bool,
    pub searchable_ink: bool,
    pub quality: PdfQuality,
    /// Presentations: every page becomes one page per layer, each adding the next layer.
    pub reveal_layers: bool,
}

impl Default for ExportLayers {
    fn default() -> Self {
        Self {
            background: true,
            annotations: true,
            searchable_ink: false,
            quality: PdfQuality::default(),
            reveal_layers: false,
        }
    }
}

pub fn export_pdf_layers(
    path: &Path,
    nb: &Notebook,
    assets: &NotebookAssets,
    page_indices: &[usize],
    layers: ExportLayers,
) -> Result<(), String> {
    let bytes = if layers.reveal_layers && layers.annotations {
        let steps = crate::model::layers::reveal_by_layer(nb, page_indices);
        let all: Vec<usize> = (0..steps.pages.len()).collect();
        export_pdf_layers_to_bytes(&steps, assets, &all, layers)?
    } else {
        export_pdf_layers_to_bytes(nb, assets, page_indices, layers)?
    };
    fs::write(path, bytes).map_err(|e| format!("Failed to export PDF: {e}"))?;
    Ok(())
}

pub fn export_pdf_layers_to_bytes(
    nb: &Notebook,
    assets: &NotebookAssets,
    page_indices: &[usize],
    layers: ExportLayers,
) -> Result<Vec<u8>, String> {
    // Boxes only cover what is below them, so that goes first.
    let clean = super::pdf_redact::safe(nb, &assets.files)?;
    let (nb, assets) = clean.as_ref().map_or((nb, assets), |c| (&c.0, &c.1));
    let edited = if layers.background && layers.annotations {
        edits::prepare(nb, assets, page_indices)?
    } else {
        None
    };
    let (nb, assets) = edited.as_ref().map_or((nb, assets), |c| (&c.0, &c.1));
    let mut doc = Document::with_version(if nb.layers.is_empty() { "1.4" } else { "1.5" });
    let pages_id = doc.new_object_id();
    let mut xobj_dedup: HashMap<(u64, usize, u8), lopdf::ObjectId> = HashMap::default();
    let mut ocg_tags: HashMap<uuid::Uuid, String> = HashMap::default();
    let mut ocg_props = Dictionary::new();
    let mut ocg_all_refs: Vec<Object> = Vec::new();
    let mut ocg_on_refs: Vec<Object> = Vec::new();
    let mut ocg_off_refs: Vec<Object> = Vec::new();
    for (i, layer) in nb.layers.iter().enumerate() {
        let ocg_id = doc.add_object(dictionary! {
            "Type" => "OCG",
            "Name" => Object::string_literal(layer.name.as_bytes()),
        });
        let tag = format!("OC{i}");
        ocg_props.set(tag.as_bytes().to_vec(), Object::Reference(ocg_id));
        ocg_tags.insert(layer.id, tag);
        let obj_ref = Object::Reference(ocg_id);
        ocg_all_refs.push(obj_ref.clone());
        let vis = if let Some(fid) = nb.focus_layer_id {
            layer.id == fid
        } else {
            layer.visible
        };
        if vis {
            ocg_on_refs.push(obj_ref);
        } else {
            ocg_off_refs.push(obj_ref);
        }
    }

    let font_regular_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
        ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
    ]));
    let font_unicode_id = add_unicode_font(&mut doc);
    let font_bold_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica-Bold".to_vec())),
        ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
    ]));

    let gs_opaque_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"ExtGState".to_vec())),
        ("CA", Object::Real(1.0)),
        ("ca", Object::Real(1.0)),
    ]));

    let base_resources = Dictionary::from_iter(vec![
        (
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![
                ("F1", Object::Reference(font_regular_id)),
                ("F2", Object::Reference(font_bold_id)),
                (UNICODE_FONT, Object::Reference(font_unicode_id)),
            ])),
        ),
        (
            "ExtGState",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "GS_OP",
                Object::Reference(gs_opaque_id),
            )])),
        ),
    ]);
    let mut sources = super::pdf_objects::SourceForms::default();
    let needed = page_indices
        .iter()
        .filter_map(|&i| nb.pages.get(i))
        .filter_map(|p| {
            Some((
                p.pdf_asset.clone().unwrap_or_else(|| "source.pdf".into()),
                p.pdf_page_index?,
            ))
        })
        .collect();
    let mut ids = BTreeMap::new();
    for &i in page_indices {
        ids.entry(i).or_insert_with(|| doc.new_object_id());
    }
    let mut page_refs: Vec<Object> = Vec::new();
    let mut sheets = Vec::with_capacity(page_indices.len());
    for &idx in page_indices {
        let Some(page) = nb.pages.get(idx) else {
            continue;
        };
        let mut page = std::borrow::Cow::Borrowed(page);
        if !layers.annotations {
            page.to_mut().clear_annotations();
        }
        if !layers.background {
            let page = page.to_mut();
            page.template = PaperTemplate::Blank;
            page.theme = PaperTheme::White;
            page.background_asset = None;
            page.pdf_page_index = None;
            page.pdf_links = std::sync::Arc::new(Vec::new());
        }
        let page = page.as_ref();
        let (w_mm, h_mm) = page.effective_dimensions_mm();
        let w_pt = w_mm * PT_PER_MM;
        let h_pt = h_mm * PT_PER_MM;

        let mut ops: Vec<Operation> = Vec::new();

        // 1. Paper background fill
        let bg = page.margin_fill.unwrap_or_else(|| page.theme.bg_color());
        ops.push(Operation::new("rg", rgb_operands(bg.r, bg.g, bg.b)));
        ops.push(Operation::new(
            "re",
            vec![0.0.into(), 0.0.into(), w_pt.into(), h_pt.into()],
        ));
        ops.push(Operation::new("f", vec![]));

        // Watermarks placed BELOW content
        for wm in &page.watermarks {
            if !wm.above_content {
                emit_watermark_pdf(&mut ops, wm, w_pt, h_pt);
            }
        }

        // 2. Paper template vector geometry
        emit_template_ops(&mut ops, page, w_mm, h_mm, h_pt);

        let mut resources = base_resources.clone();
        let mut objects = Dictionary::new();
        if let Some(form) = sources.get(&mut doc, page, assets, &needed)? {
            objects.set("Background", form);
            // A turned page: the source page is drawn through the matching quarter-turn matrix.
            let turn = sheet_turn(page);
            if let Some(m) = turn {
                ops.push(Operation::new("q", vec![]));
                ops.push(Operation::new(
                    "cm",
                    m.iter().map(|v| Object::from(*v)).collect(),
                ));
            }
            ops.push(Operation::new(
                "Do",
                vec![Object::Name(b"Background".to_vec())],
            ));
            if turn.is_some() {
                ops.push(Operation::new("Q", vec![]));
            }
        }
        let paper = page
            .background_asset
            .as_ref()
            .map(|key| crate::model::ink::PageImage {
                id: page.id,
                asset_name: key.clone(),
                // Unrotated size, centred on the turned page, then turned by the page's rotation.
                x: (w_mm - page.width_mm) / 2.0,
                y: (h_mm - page.height_mm) / 2.0,
                width: page.width_mm,
                height: page.height_mm,
                rotation_deg: page.rotation_deg as f32,
                ..Default::default()
            });
        for (i, img) in paper.iter().chain(&page.images).enumerate() {
            let bytes = assets
                .files
                .get(&img.asset_name)
                .ok_or_else(|| format!("Missing image {}", img.asset_name))?;
            let q_key = layers.quality as u8;
            let key = (content_hash(bytes), bytes.len(), q_key);
            let name = format!("Image{i}");
            let xobj_id = if let Some(&existing_id) = xobj_dedup.get(&key) {
                existing_id
            } else {
                let max_ok = layers.quality.limits().map(|(m, _)| m).unwrap_or(u32::MAX);
                let id = if let Some((jw, jh)) = baseline_rgb_jpeg_dims(bytes)
                    && jw.max(jh) <= max_ok
                {
                    let dict = lopdf::dictionary! {
                        "Type"=>"XObject","Subtype"=>"Image","Width"=>jw as i64,"Height"=>jh as i64,
                        "BitsPerComponent"=>8,"ColorSpace"=>"DeviceRGB","Filter"=>"DCTDecode",
                    };
                    doc.add_object(Stream::new(dict, bytes.clone()))
                } else {
                    let rgba = image::load_from_memory(bytes)
                        .map_err(|e| e.to_string())?
                        .to_rgba8();
                    let (w, h, rgba, jpeg) = squeeze_image(rgba, layers.quality);
                    let mut dict = lopdf::dictionary! {
                        "Type"=>"XObject","Subtype"=>"Image","Width"=>w as i64,"Height"=>h as i64,
                        "BitsPerComponent"=>8,"ColorSpace"=>"DeviceRGB",
                    };
                    if let Some(jpg) = jpeg {
                        dict.set("Filter", "DCTDecode");
                        doc.add_object(Stream::new(dict, jpg))
                    } else {
                        let raw = rgba.as_raw();
                        let cap = (w * h) as usize;
                        let mut rgb = Vec::with_capacity(cap * 3);
                        let mut alpha = Vec::with_capacity(cap);
                        let mut has_alpha = false;
                        for px in raw.as_chunks::<4>().0 {
                            rgb.push(px[0]);
                            rgb.push(px[1]);
                            rgb.push(px[2]);
                            alpha.push(px[3]);
                            if px[3] < 255 {
                                has_alpha = true;
                            }
                        }
                        if has_alpha {
                            let mut mask = dict.clone();
                            mask.set("ColorSpace", "DeviceGray");
                            let smask_stream = if let Some(comp) = flate_compress(&alpha) {
                                mask.set("Filter", "FlateDecode");
                                Stream::new(mask, comp)
                            } else {
                                Stream::new(mask, alpha)
                            };
                            dict.set("SMask", doc.add_object(smask_stream));
                        }
                        let main_stream = if let Some(comp) = flate_compress(&rgb) {
                            dict.set("Filter", "FlateDecode");
                            Stream::new(dict, comp)
                        } else {
                            Stream::new(dict, rgb)
                        };
                        doc.add_object(main_stream)
                    }
                };
                xobj_dedup.insert(key, id);
                id
            };
            objects.set(name.as_bytes(), Object::Reference(xobj_id));
            let opened = begin_ocg(&mut ops, img.layer_id, &ocg_tags);
            emit_image(&mut ops, img, &name, h_pt);
            end_ocg(&mut ops, opened);
        }
        resources.set("XObject", objects);
        if !ocg_props.is_empty() {
            resources.set("Properties", ocg_props.clone());
        }
        add_opacity_states(&mut resources, page);
        let resources_id = doc.add_object(resources);
        // 4. and 5. Ink: markers, then pens
        ops.push(Operation::new("J", vec![1.into()])); // round cap
        ops.push(Operation::new("j", vec![1.into()])); // round join
        // The ink itself is written at the end, for all pages at once.
        let under = std::mem::take(&mut ops);

        // 6. Geometric Vector Shapes
        for shape in &page.shapes {
            let opened = begin_ocg(&mut ops, shape.layer_id, &ocg_tags);
            emit_vector_shape(&mut ops, shape, h_pt);
            end_ocg(&mut ops, opened);
        }
        ops.push(Operation::new("gs", vec![Object::Name(b"GS_OP".to_vec())]));

        // 7. Rich Text Boxes
        for tb in &page.text_boxes {
            let opened_tb = begin_ocg(&mut ops, tb.layer_id, &ocg_tags);
            emit_text_box(&mut ops, tb, h_pt);
            end_ocg(&mut ops, opened_tb);
        }

        // Editable source glyphs were removed before embedding. Draw the new text here.
        for ov in &page.pdf_text_overrides {
            if page.pdf_page_index.is_some() && !edits::visible(nb, ov.layer_id) {
                continue;
            }
            let is_pdf = page.pdf_page_index.is_some();
            // A committed text edit cannot be toggled independently of the rewritten background.
            let opened = begin_ocg(&mut ops, if is_pdf { None } else { ov.layer_id }, &ocg_tags);
            if is_pdf {
                draw::emit_pdf_replacement(&mut ops, ov, page)?;
            } else {
                emit_replacement(&mut ops, ov, h_pt, true)?;
            }
            end_ocg(&mut ops, opened);
        }

        // 8. Sticky Notes
        for sn in &page.sticky_notes {
            let opened_sn = begin_ocg(&mut ops, sn.layer_id, &ocg_tags);
            ops.push(Operation::new(
                "rg",
                rgb_operands(sn.color.r, sn.color.g, sn.color.b),
            ));
            ops.push(Operation::new(
                "re",
                vec![
                    (sn.x * PT_PER_MM).into(),
                    (h_pt - (sn.y + sn.height) * PT_PER_MM).into(),
                    (sn.width * PT_PER_MM).into(),
                    (sn.height * PT_PER_MM).into(),
                ],
            ));
            ops.push(Operation::new("f", vec![]));
            let inner = |y: f32, height: f32, text: &str, size: f32, bold| TextBox {
                x: sn.x + 1.0,
                y,
                width: sn.width - 2.0,
                height,
                text: text.to_owned(),
                font_size_pt: size,
                bold,
                color: RgbaColor::rgb(30, 30, 35),
                ..Default::default()
            };
            let mut top = sn.y + 1.0;
            if !sn.title.trim().is_empty() {
                emit_text_box(&mut ops, &inner(top, 7.0, &sn.title, 11.0, true), h_pt);
                top += 6.0;
            }
            let rest = (sn.y + sn.height - top).max(1.0);
            emit_text_box(&mut ops, &inner(top, rest, &sn.text, 10.0, false), h_pt);
            end_ocg(&mut ops, opened_sn);
        }

        // 9. Unrevealed Occlusion Tape strips
        for strip in &page.tape_strips {
            if strip.revealed || strip.points.len() < 2 {
                continue;
            }
            let opened_tp = begin_ocg(&mut ops, strip.layer_id, &ocg_tags);
            ops.push(Operation::new(
                "RG",
                rgb_operands(strip.color.r, strip.color.g, strip.color.b),
            ));
            ops.push(Operation::new(
                "w",
                vec![(strip.width_mm * PT_PER_MM).into()],
            ));
            let first = strip.points[0];
            ops.push(Operation::new(
                "m",
                vec![
                    (first.0 * PT_PER_MM).into(),
                    (h_pt - first.1 * PT_PER_MM).into(),
                ],
            ));
            for &(x, y) in strip.points.iter().skip(1) {
                ops.push(Operation::new(
                    "l",
                    vec![(x * PT_PER_MM).into(), (h_pt - y * PT_PER_MM).into()],
                ));
            }
            ops.push(Operation::new("S", vec![]));
            end_ocg(&mut ops, opened_tp);
        }

        // 9b. Scaled Vector Measurements
        for m in &page.measurements {
            let opened_m = begin_ocg(&mut ops, m.layer_id, &ocg_tags);
            emit_measurement_pdf(&mut ops, page, m, h_pt);
            end_ocg(&mut ops, opened_m);
        }

        // 9c. Watermarks ABOVE content + Permanently applied Area/Text Redactions
        for wm in &page.watermarks {
            if wm.above_content {
                emit_watermark_pdf(&mut ops, wm, w_pt, h_pt);
            }
        }
        for red in &page.redactions {
            if !red.applied {
                continue;
            }
            let x = red.rect_mm[0].min(red.rect_mm[2]) * PT_PER_MM;
            let top = red.rect_mm[1].min(red.rect_mm[3]);
            let rw = (red.rect_mm[2] - red.rect_mm[0]).abs() * PT_PER_MM;
            let rh = (red.rect_mm[3] - red.rect_mm[1]).abs() * PT_PER_MM;
            let y = h_pt - top * PT_PER_MM - rh;
            ops.push(Operation::new(
                "rg",
                rgb_operands(red.fill_color.r, red.fill_color.g, red.fill_color.b),
            ));
            ops.push(Operation::new(
                "re",
                vec![x.into(), y.into(), rw.into(), rh.into()],
            ));
            ops.push(Operation::new("f", vec![]));
            if let Some(label) = red.label() {
                ops.push(Operation::new("rg", rgb_operands(255, 255, 255)));
                emit_pdf_text(&mut ops, "F1", 8.5, x + 2.0, y + rh * 0.35, label);
            }
        }

        if layers.searchable_ink && layers.annotations {
            ops.push(Operation::new("q", vec![]));
            let spans = (page.recognized_ink.iter())
                .map(|s| (s.bounds.min_x, s.bounds.max_y, s.text.as_str()))
                .chain(
                    (page.ocr_spans.iter())
                        .map(|s| (s.bounds.min_x, s.bounds.max_y, s.text.as_str())),
                )
                .chain(page.images.iter().filter_map(|im| {
                    let text = im.ocr_text.as_deref().or(im.latex_source.as_deref())?;
                    Some((im.x, im.y + im.height, text))
                }));
            for (x, bottom, text) in spans.filter(|(.., text)| !text.trim().is_empty()) {
                let start = ops.len();
                emit_pdf_text(
                    &mut ops,
                    UNICODE_FONT,
                    10.0,
                    x * PT_PER_MM,
                    h_pt - bottom * PT_PER_MM,
                    text,
                );
                ops.insert(start + 1, Operation::new("Tr", vec![3.into()]));
            }
            ops.push(Operation::new("Q", vec![]));
        }
        let content_id = doc.new_object_id();
        sheets.push(ink::Sheet {
            id: content_id,
            under,
            strokes: if layers.annotations {
                &nb.pages[idx].strokes
            } else {
                &[]
            },
            over: ops,
            height_pt: h_pt,
        });

        let page_id = ids[&idx];
        let mut page_dict = Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.0.into(), 0.0.into(), w_pt.into(), h_pt.into()]),
            ),
            ("Resources", Object::Reference(resources_id)),
            ("Contents", Object::Reference(content_id)),
        ]);
        if let Some([cl, ct, cr, cb]) = page.crop_margins_mm {
            let cx0 = (cl * PT_PER_MM).clamp(0.0, (w_pt - 18.0).max(0.0));
            let cx1 = (w_pt - cr * PT_PER_MM).clamp(cx0 + 18.0, w_pt);
            let cy0 = (cb * PT_PER_MM).clamp(0.0, (h_pt - 18.0).max(0.0));
            let cy1 = (h_pt - ct * PT_PER_MM).clamp(cy0 + 18.0, h_pt);
            page_dict.set(
                "CropBox",
                Object::Array(vec![cx0.into(), cy0.into(), cx1.into(), cy1.into()]),
            );
        }
        let mut links = Vec::new();
        for link in page.pdf_links.iter() {
            let r = link.rect;
            let mut annot = lopdf::dictionary! {
                "Type"=>"Annot","Subtype"=>"Link","Border"=>vec![0.into(),0.into(),0.into()],
                "Rect"=>[r.min_x*PT_PER_MM,h_pt-r.max_y*PT_PER_MM,r.max_x*PT_PER_MM,h_pt-r.min_y*PT_PER_MM].map(Object::from).to_vec()
            };
            if let Some(target) = link.target_page_index.and_then(|i| ids.get(&i)) {
                annot.set(
                    "Dest",
                    vec![Object::Reference(*target), Object::Name(b"Fit".to_vec())],
                );
            } else if let Some(uri) = &link.external_uri {
                annot.set(
                    "A",
                    lopdf::dictionary! {"S"=>"URI","URI"=>Object::string_literal(uri.as_bytes())},
                );
            } else {
                continue;
            }
            links.push(Object::Reference(doc.add_object(annot)));
        }
        if layers.annotations {
            annotations::append(
                &mut doc, page, page_id, h_pt, &ocg_tags, &ocg_props, &mut links,
            );
        }
        page_dict.set("Annots", links);
        doc.objects.insert(page_id, Object::Dictionary(page_dict));
        page_refs.push(Object::Reference(page_id));
    }

    ink::write_sheets(&mut doc, sheets, &ocg_tags)?;
    let pages_dict = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Count", Object::Integer(page_refs.len() as i64)),
        ("Kids", Object::Array(page_refs)),
    ]);
    doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    fn add_outline(
        doc: &mut Document,
        entries: &[OutlineItem],
        ids: &BTreeMap<usize, ObjectId>,
        parent: Option<u32>,
    ) {
        for item in entries {
            let next = ids
                .get(&item.page_index)
                .map(|&id| {
                    doc.add_bookmark(
                        lopdf::Bookmark::new(item.title.clone(), [0., 0., 0.], 0, id),
                        parent,
                    )
                })
                .or(parent);
            add_outline(doc, &item.children, ids, next);
        }
    }
    add_outline(&mut doc, &nb.outline, &ids, None);
    if let Some(outline) = doc.build_outline() {
        doc.get_dictionary_mut(catalog_id)
            .map_err(|e| e.to_string())?
            .set("Outlines", outline);
    }
    if !ocg_all_refs.is_empty() {
        let mut d_dict = dictionary! {
            "BaseState" => "ON",
            "Order" => Object::Array(ocg_all_refs.clone()),
        };
        if !ocg_on_refs.is_empty() {
            d_dict.set("ON", Object::Array(ocg_on_refs));
        }
        if !ocg_off_refs.is_empty() {
            d_dict.set("OFF", Object::Array(ocg_off_refs));
        }
        let oc_props = dictionary! {
            "OCGs" => Object::Array(ocg_all_refs),
            "D" => Object::Dictionary(d_dict),
        };
        doc.get_dictionary_mut(catalog_id)
            .map_err(|e| e.to_string())?
            .set("OCProperties", Object::Dictionary(oc_props));
    }
    doc.prune_objects();
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to export PDF: {e}"))?;
    Ok(out)
}

fn rgb_operands(r: u8, g: u8, b: u8) -> Vec<Object> {
    vec![
        (r as f32 / 255.0).into(),
        (g as f32 / 255.0).into(),
        (b as f32 / 255.0).into(),
    ]
}

/// Encode UTF-8 text into WinAnsi (Windows-1252) bytes for PDF Type1 streams, preserving
/// Latin-1 accented characters and common typographic punctuation instead of dropping them.
fn encode_winansi(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let b = match ch {
            '\u{0020}'..='\u{007E}' | '\u{00A0}'..='\u{00FF}' => ch as u8,
            '€' => 0x80,
            '‚' => 0x82,
            'ƒ' => 0x83,
            '„' => 0x84,
            '…' => 0x85,
            '†' => 0x86,
            '‡' => 0x87,
            '‰' => 0x89,
            'Š' => 0x8A,
            '‹' => 0x8B,
            'Œ' => 0x8C,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            '™' => 0x99,
            'š' => 0x9A,
            '›' => 0x9B,
            'œ' => 0x9C,
            'Ÿ' => 0x9F,
            c if c.is_control() => continue,
            _ => b'?',
        };
        out.push(b);
    }
    out
}

#[cfg(test)]
#[path = "pdf_io/preservation_tests.rs"]
mod preservation_tests;

/// Render one page of a notebook to a PNG, `width_px` wide, by exporting it through the vector PDF
/// writer and rasterising that. The preview is therefore exactly what Export PDF produces: true
/// template, true stroke widths, real text and shapes, at any resolution. Used for the library
/// cards, so they stay sharp on high-DPI displays.
pub fn render_page_preview_png(
    nb: &Notebook,
    assets: &NotebookAssets,
    page_index: usize,
    width_px: u32,
) -> Result<Vec<u8>, String> {
    render_page_png(nb, assets, page_index, width_px, ExportLayers::default())
}

/// Wrap a single PDF page decode/render call in `catch_unwind` so a malformed stream
/// fails only that page instead of crashing the whole process.
pub fn safe_render_page<F, T>(page_idx: usize, render_fn: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(render_fn)) {
        Ok(res) => res,
        Err(_) => Err(format!(
            "Renderer panicked while decoding page {}",
            page_idx + 1
        )),
    }
}

/// Plan safe PDF rasterization dimensions and scale *before* allocating a pixel buffer inside
/// `hayro::render`. Rejects non-finite/empty page boxes and caps output at 4096 px / 16.7M pixels.
pub(crate) fn plan_pdf_render_scale(w: f32, h: f32, target_px: u16) -> Option<(f32, usize, usize)> {
    bounded_pdf_scale(w, h, w.max(h), f32::from(target_px.clamp(64, 4096)))
}

fn bounded_pdf_scale(w: f32, h: f32, reference: f32, pixels: f32) -> Option<(f32, usize, usize)> {
    const MAX_DIM_PX: f64 = 4096.0;
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (w, h) = (f64::from(w), f64::from(h));
    let scale = (f64::from(pixels) / f64::from(reference))
        .min(8.0)
        .min(MAX_DIM_PX / w)
        .min(MAX_DIM_PX / h);
    let width = (w * scale).round().clamp(1.0, MAX_DIM_PX) as usize;
    let height = (h * scale).round().clamp(1.0, MAX_DIM_PX) as usize;
    Some((scale as f32, width, height))
}

pub fn render_page_rgb(
    nb: &Notebook,
    assets: &NotebookAssets,
    page_index: usize,
    width_px: u32,
    layers: ExportLayers,
) -> Result<image::RgbImage, String> {
    use hayro::hayro_syntax::Pdf;
    if page_index >= nb.pages.len() {
        return Err("page index out of range".into());
    }
    let bytes = export_pdf_layers_to_bytes(nb, assets, &[page_index], layers)?;
    let pdf = Pdf::new(std::sync::Arc::new(bytes))
        .map_err(|e| format!("preview PDF unreadable: {e:?}"))?;
    let page = pdf.pages().first().ok_or("preview PDF has no page")?;
    render_open_page(page, page_index, width_px.clamp(32, 4096))
}

/// A picture of a page, `width_px` wide unless that gets too large.
pub(super) fn render_open_page(
    page: &hayro::hayro_syntax::page::Page<'_>,
    page_index: usize,
    width_px: u32,
) -> Result<image::RgbImage, String> {
    use hayro::{RenderCache, RenderSettings};
    let (w, h) = page.render_dimensions();
    let (scale, width, height) = bounded_pdf_scale(w, h, w, width_px as f32)
        .ok_or_else(|| "invalid PDF page dimensions".to_string())?;
    let settings = RenderSettings {
        x_scale: scale,
        y_scale: scale,
        width: Some(width as u16),
        height: Some(height as u16),
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let bitmap = safe_render_page(page_index, || {
        Ok(hayro::render(
            page,
            &RenderCache::new(),
            &Default::default(),
            &settings,
        ))
    })?;
    let (bw, bh) = (bitmap.width() as u32, bitmap.height() as u32);
    // The bitmap is premultiplied; the page is opaque (white background), so alpha is 255.
    let mut rgb = Vec::with_capacity((bw * bh * 3) as usize);
    for px in bitmap.data_as_u8_slice().as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    image::RgbImage::from_raw(bw, bh, rgb)
        .ok_or_else(|| "rendered RGB buffer size mismatch".to_string())
}

/// Fast direct-from-PDF cover thumbnail renderer using `hayro` only (zero `lopdf` parsing),
/// used when saving large PDF notebooks so saving stays instant.
pub fn render_pdf_asset_thumb_png(
    pdf_bytes: std::sync::Arc<Vec<u8>>,
    pdf_page_idx: usize,
    width_px: u32,
) -> Result<Vec<u8>, String> {
    use hayro::{RenderCache, RenderSettings, hayro_syntax::Pdf};
    use image::ImageEncoder as _;
    let pdf = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Pdf::new(pdf_bytes)))
        .map_err(|_| "PDF thumbnail parser panicked".to_owned())?
        .map_err(|e| format!("PDF thumbnail unreadable: {e:?}"))?;
    let page = pdf
        .pages()
        .get(pdf_page_idx)
        .ok_or("PDF page index out of range")?;
    let (w, h) = page.render_dimensions();
    let (scale, width, height) = bounded_pdf_scale(w, h, w, width_px.clamp(32, 1024) as f32)
        .ok_or_else(|| "invalid PDF page dimensions".to_string())?;
    let settings = RenderSettings {
        x_scale: scale,
        y_scale: scale,
        width: Some(width as u16),
        height: Some(height as u16),
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let bitmap = safe_render_page(pdf_page_idx, || {
        Ok(hayro::render(
            page,
            &RenderCache::new(),
            &Default::default(),
            &settings,
        ))
    })?;
    let (bw, bh) = (bitmap.width() as u32, bitmap.height() as u32);
    let mut rgb = Vec::with_capacity((bw * bh * 3) as usize);
    for px in bitmap.data_as_u8_slice().as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    )
    .write_image(&rgb, bw, bh, image::ExtendedColorType::Rgb8)
    .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

pub fn render_page_png(
    nb: &Notebook,
    assets: &NotebookAssets,
    page_index: usize,
    width_px: u32,
    layers: ExportLayers,
) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let rgb = render_page_rgb(nb, assets, page_index, width_px, layers)?;
    let (bw, bh) = rgb.dimensions();
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    )
    .write_image(rgb.as_raw(), bw, bh, image::ExtendedColorType::Rgb8)
    .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
#[path = "pdf_io/preview_tests.rs"]
mod preview_tests;

#[cfg(test)]
#[path = "pdf_io/quality_tests.rs"]
mod quality_tests;
