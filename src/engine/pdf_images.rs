//! Inspect, extract, replace, and remove embedded raster Image XObjects in a PDF.

use std::collections::BTreeSet;
use std::io::Write as _;

use lopdf::content::Content;
use lopdf::{Document, Object, ObjectId, Stream, dictionary};

use super::pdf_files::{save, unpack_within};

const MAX_IMAGES: usize = 500;
const MAX_IMAGE_STREAM_BYTES: usize = 64 << 20;
const MAX_IMAGE_EDGE: u32 = 16_384;
const MAX_IMAGE_PIXELS: u64 = 100_000_000;

/// Metadata for a raster Image XObject referenced by a PDF page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfEmbeddedImage {
    pub page_index: usize,
    pub xobj_name: String,
    pub object_id: (u32, u16),
    pub width_px: u32,
    pub height_px: u32,
    pub byte_len: usize,
}

fn inherited_resources(doc: &Document, mut page_id: ObjectId) -> Option<lopdf::Dictionary> {
    let mut seen = BTreeSet::new();
    while seen.insert(page_id) {
        let dict = doc.get_dictionary(page_id).ok()?;
        if let Ok(res) = dict.get(b"Resources") {
            let (_, obj) = doc.dereference(res).ok()?;
            return obj.as_dict().ok().cloned();
        }
        page_id = dict.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn flate_compress(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

fn stream_filter_name(doc: &Document, stream: &Stream) -> Option<Vec<u8>> {
    let filter_obj = stream.dict.get(b"Filter").ok()?;
    let (_, resolved) = doc.dereference(filter_obj).ok()?;
    match resolved {
        Object::Name(n) => Some(n.clone()),
        Object::Array(arr) if arr.len() == 1 => arr[0].as_name().ok().map(|n| n.to_vec()),
        _ => None,
    }
}

fn color_space_components(doc: &Document, stream: &Stream) -> Result<usize, String> {
    let Ok(cs_obj) = stream.dict.get(b"ColorSpace") else {
        return Err("Embedded image has no color space".to_owned());
    };
    let (_, resolved) = doc
        .dereference(cs_obj)
        .map_err(|_| "Invalid image color space".to_owned())?;
    match resolved {
        Object::Name(name) => match name.as_slice() {
            b"DeviceGray" | b"G" => Ok(1),
            b"DeviceRGB" | b"RGB" => Ok(3),
            b"DeviceCMYK" | b"CMYK" => Ok(4),
            other => Err(format!(
                "Unsupported color space {}",
                String::from_utf8_lossy(other)
            )),
        },
        Object::Array(arr) if !arr.is_empty() => {
            if let Ok(kind) = arr[0].as_name() {
                match kind {
                    b"ICCBased" => {
                        if let Some(id) = arr.get(1).and_then(|o| o.as_reference().ok())
                            && let Ok(prof) = doc.get_object(id).and_then(Object::as_stream)
                            && let Ok(n) = prof.dict.get(b"N").and_then(Object::as_i64)
                            && matches!(n, 1 | 3 | 4)
                        {
                            return Ok(n as usize);
                        }
                        Ok(3)
                    }
                    b"CalGray" => Ok(1),
                    b"CalRGB" | b"Lab" => Ok(3),
                    _ => Err("Unsupported image color space".to_owned()),
                }
            } else {
                Err("Unsupported image color space".to_owned())
            }
        }
        _ => Err("Unsupported image color space".to_owned()),
    }
}

/// List embedded raster Image XObjects across all pages of `pdf_bytes`.
pub fn list_pdf_images(pdf_bytes: &[u8]) -> Result<Vec<PdfEmbeddedImage>, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for images: {e}"))?;
    let mut out = Vec::new();
    for (page_index, (_num, page_id)) in doc.get_pages().into_iter().enumerate() {
        let Some(resources) = inherited_resources(&doc, page_id) else {
            continue;
        };
        let Ok(xobj_entry) = resources.get(b"XObject") else {
            continue;
        };
        let Ok((_, Object::Dictionary(xobjs))) = doc.dereference(xobj_entry) else {
            continue;
        };
        for (raw_name, val) in xobjs.iter() {
            if out.len() >= MAX_IMAGES {
                return Ok(out);
            }
            let Ok(obj_id) = val.as_reference() else {
                continue;
            };
            let Ok(stream) = doc.get_object(obj_id).and_then(Object::as_stream) else {
                continue;
            };
            let is_image = stream
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                .is_some_and(|n| n == b"Image");
            if !is_image {
                continue;
            }
            let width_px = stream
                .dict
                .get(b"Width")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            let height_px = stream
                .dict
                .get(b"Height")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            out.push(PdfEmbeddedImage {
                page_index,
                xobj_name: String::from_utf8_lossy(raw_name).into_owned(),
                object_id: obj_id,
                width_px,
                height_px,
                byte_len: stream.content.len(),
            });
        }
    }
    Ok(out)
}

/// Extract an embedded raster Image XObject as PNG bytes (bounded to 64 MiB / 16,384 px / 100M px).
pub fn extract_pdf_image_png(pdf_bytes: &[u8], object_id: (u32, u16)) -> Result<Vec<u8>, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for image: {e}"))?;
    let stream = doc
        .get_object(object_id)
        .and_then(Object::as_stream)
        .map_err(|_| "Image object not found".to_owned())?;
    if stream
        .dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name().ok())
        != Some(b"Image")
    {
        return Err("Object is not an image".to_owned());
    }
    let width = stream
        .dict
        .get(b"Width")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0 && v <= MAX_IMAGE_EDGE)
        .ok_or_else(|| "Unsupported image width".to_owned())?;
    let height = stream
        .dict
        .get(b"Height")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0 && v <= MAX_IMAGE_EDGE)
        .ok_or_else(|| "Unsupported image height".to_owned())?;
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("Image has too many pixels to extract".to_owned());
    }

    let filter = stream_filter_name(&doc, stream);
    let dyn_img = if filter.as_deref() == Some(b"DCTDecode") {
        if stream.content.len() > MAX_IMAGE_STREAM_BYTES {
            return Err("Image exceeds 64 MB limit".to_owned());
        }
        image::load_from_memory(&stream.content)
            .map_err(|e| format!("Could not decode JPEG image: {e}"))?
    } else {
        let bpc = stream
            .dict
            .get(b"BitsPerComponent")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(8);
        if bpc != 8 {
            return Err(format!("Unsupported {bpc}-bit image encoding"));
        }
        let raw = if stream.dict.has(b"Filter") {
            unpack_within(stream, MAX_IMAGE_STREAM_BYTES)?
        } else if stream.content.len() > MAX_IMAGE_STREAM_BYTES {
            return Err("Image exceeds 64 MB limit".to_owned());
        } else {
            stream.content.clone()
        };
        let comps = color_space_components(&doc, stream)?;
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(comps))
            .ok_or_else(|| "Image size overflow".to_owned())?;
        if raw.len() < expected {
            return Err("Image stream is shorter than its dimensions".to_owned());
        }
        match comps {
            1 => image::GrayImage::from_raw(width, height, raw[..expected].to_vec())
                .map(image::DynamicImage::ImageLuma8)
                .ok_or_else(|| "Invalid grayscale image buffer".to_owned())?,
            3 => image::RgbImage::from_raw(width, height, raw[..expected].to_vec())
                .map(image::DynamicImage::ImageRgb8)
                .ok_or_else(|| "Invalid RGB image buffer".to_owned())?,
            4 => {
                let mut rgb = Vec::with_capacity((width * height * 3) as usize);
                for px in raw[..expected].as_chunks::<4>().0 {
                    let (c, m, y, k) = (
                        px[0] as f32 / 255.0,
                        px[1] as f32 / 255.0,
                        px[2] as f32 / 255.0,
                        px[3] as f32 / 255.0,
                    );
                    rgb.push(((1.0 - c) * (1.0 - k) * 255.0).round() as u8);
                    rgb.push(((1.0 - m) * (1.0 - k) * 255.0).round() as u8);
                    rgb.push(((1.0 - y) * (1.0 - k) * 255.0).round() as u8);
                }
                image::RgbImage::from_raw(width, height, rgb)
                    .map(image::DynamicImage::ImageRgb8)
                    .ok_or_else(|| "Invalid CMYK image buffer".to_owned())?
            }
            _ => return Err("Unsupported image channel count".to_owned()),
        }
    };

    let mut out = std::io::Cursor::new(Vec::new());
    dyn_img
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to encode PNG: {e}"))?;
    Ok(out.into_inner())
}

/// Replace an existing raster Image XObject stream in-place with `new_image_bytes`.
pub fn replace_pdf_image(
    pdf_bytes: &[u8],
    object_id: (u32, u16),
    new_image_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    if new_image_bytes.len() > MAX_IMAGE_STREAM_BYTES {
        return Err("Replacement picture exceeds 64 MB limit".to_owned());
    }
    let dyn_img = image::load_from_memory(new_image_bytes)
        .map_err(|e| format!("Could not read replacement picture: {e}"))?;
    let (w, h) = (dyn_img.width(), dyn_img.height());
    if w == 0 || h == 0 || w > MAX_IMAGE_EDGE || h > MAX_IMAGE_EDGE {
        return Err("Replacement picture dimensions are not supported".to_owned());
    }
    if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
        return Err("Replacement picture has too many pixels".to_owned());
    }

    let mut doc =
        Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for replace: {e}"))?;
    let existing = doc
        .get_object(object_id)
        .and_then(Object::as_stream)
        .map_err(|_| "Image object not found".to_owned())?;
    if existing
        .dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name().ok())
        != Some(b"Image")
    {
        return Err("Object is not an image".to_owned());
    }

    let is_jpeg = image::guess_format(new_image_bytes).ok() == Some(image::ImageFormat::Jpeg);
    let (cs, filter, payload) = match (is_jpeg, &dyn_img) {
        (true, image::DynamicImage::ImageLuma8(_)) => {
            ("DeviceGray", "DCTDecode", new_image_bytes.to_vec())
        }
        (true, image::DynamicImage::ImageRgb8(_)) => {
            ("DeviceRGB", "DCTDecode", new_image_bytes.to_vec())
        }
        _ => {
            let rgba = dyn_img.to_rgba8();
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for px in rgba.as_raw().as_chunks::<4>().0 {
                let a = f32::from(px[3]) / 255.0;
                for &c in &px[..3] {
                    rgb.push((f32::from(c) * a + 255.0 * (1.0 - a)).round() as u8);
                }
            }
            ("DeviceRGB", "FlateDecode", flate_compress(&rgb)?)
        }
    };

    let dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => i64::from(w),
        "Height" => i64::from(h),
        "BitsPerComponent" => 8_i64,
        "ColorSpace" => cs,
        "Filter" => filter,
    };
    let mut new_stream = Stream::new(dict, payload);
    new_stream.allows_compression = false;
    doc.objects.insert(object_id, Object::Stream(new_stream));
    save(&mut doc).map_err(|e| format!("Failed to write PDF: {e}"))
}

/// Remove references to `xobj_name` (`Do` operator and `/Resources /XObject` entry) on `page_index`.
pub fn remove_pdf_image(
    pdf_bytes: &[u8],
    page_index: usize,
    xobj_name: &str,
) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for remove: {e}"))?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let Some(&page_id) = pages.get(page_index) else {
        return Err("Page index out of range".to_owned());
    };
    let target_name = xobj_name.as_bytes();

    // Strip `/name Do` from each page content stream.
    for cid in doc.get_page_contents(page_id) {
        let Ok(stream) = doc.get_object(cid).and_then(Object::as_stream) else {
            continue;
        };
        let raw = if stream.dict.has(b"Filter") {
            unpack_within(stream, MAX_IMAGE_STREAM_BYTES)?
        } else {
            stream.content.clone()
        };
        let Ok(mut content) = Content::decode(&raw) else {
            continue;
        };
        let before = content.operations.len();
        content.operations.retain(|op| {
            !(op.operator == "Do"
                && op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .is_some_and(|n| n == target_name))
        });
        if content.operations.len() != before {
            let encoded = content.encode().map_err(|e| e.to_string())?;
            doc.objects.insert(
                cid,
                Object::Stream(Stream::new(lopdf::Dictionary::new(), encoded)),
            );
        }
    }

    // Clone inherited resources onto the page only if needed so other pages remain intact.
    if let Some(mut res) = inherited_resources(&doc, page_id) {
        let xobj_ref = res.get(b"XObject").ok().and_then(|o| o.as_reference().ok());
        if let Some(xref) = xobj_ref
            && let Ok(mut xdict) = doc.get_dictionary(xref).cloned()
        {
            xdict.remove(target_name);
            let new_xdict_id = doc.add_object(xdict);
            res.set("XObject", new_xdict_id);
        } else if let Ok(Object::Dictionary(xdict)) = res.get_mut(b"XObject") {
            xdict.remove(target_name);
        }
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.set("Resources", res);
        }
    }
    save(&mut doc).map_err(|e| format!("Failed to write PDF: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::pdf_files::pdf_from_image;
    use std::sync::Arc;

    fn solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(w, h, image::Rgb(rgb))
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    fn count_color(pdf_bytes: &[u8], pred: impl Fn(&[u8]) -> bool) -> usize {
        let pdf = hayro::hayro_syntax::Pdf::new(Arc::new(pdf_bytes.to_vec())).unwrap();
        let pix = hayro::render(
            &pdf.pages()[0],
            &hayro::RenderCache::new(),
            &Default::default(),
            &Default::default(),
        );
        pix.data_as_u8_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| pred(*px))
            .count()
    }

    #[test]
    fn list_extract_replace_and_remove_embedded_pdf_image() {
        let blue_png = solid_png(24, 16, [0, 0, 255]);
        let pdf_bytes = pdf_from_image("blue.png", &blue_png).unwrap();

        let list = list_pdf_images(&pdf_bytes).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].xobj_name, "Im0");
        assert_eq!((list[0].width_px, list[0].height_px), (24, 16));

        let extracted = extract_pdf_image_png(&pdf_bytes, list[0].object_id).unwrap();
        let img = image::load_from_memory(&extracted).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (24, 16));
        assert!(img.get_pixel(4, 4)[2] > 240);

        let red_png = solid_png(32, 20, [255, 0, 0]);
        let replaced = replace_pdf_image(&pdf_bytes, list[0].object_id, &red_png).unwrap();
        let red_px = count_color(&replaced, |px| px[0] > 220 && px[1] < 20 && px[2] < 20);
        assert!(red_px > 50_000, "expected red image pixels, got {red_px}");
        let list_after = list_pdf_images(&replaced).unwrap();
        assert_eq!((list_after[0].width_px, list_after[0].height_px), (32, 20));

        let removed = remove_pdf_image(&replaced, 0, "Im0").unwrap();
        assert!(list_pdf_images(&removed).unwrap().is_empty());
        let leftover_red = count_color(&removed, |px| px[0] > 220 && px[1] < 20 && px[2] < 20);
        assert_eq!(leftover_red, 0);
    }
}
