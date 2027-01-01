//! Embedded file attachments (`/Names /EmbeddedFiles`), PDF page labels (`/PageLabels`),
//! and converters for combining pictures, plain text, and Word (`.docx`) files into PDF.

use std::io::Write as _;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rustc_hash::FxHashSet;

use super::{Source, entry, follow, list, pdf_text, save, sub, text, unpack_within};

pub const MAX_ATTACHMENTS: usize = 64;
pub const MAX_ATTACHMENT_BYTES: usize = 64 << 20;
const MAX_IMAGE_BYTES: usize = 64 << 20;
const MAX_IMAGE_EDGE: u32 = 16_384;
const MAX_IMAGE_PIXELS: u64 = 100_000_000;
const MAX_TEXT_BYTES: usize = 16 << 20;
const MAX_DOCX_BYTES: usize = 64 << 20;

/// Metadata for an embedded file inside a PDF's `/Names /EmbeddedFiles` name tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub description: String,
    pub size: usize,
    pub mime: String,
}

/// Numbering style for a `/PageLabels` range (ISO 32000 12.4.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelStyle {
    #[default]
    Decimal,
    RomanUpper,
    RomanLower,
    AlphaUpper,
    AlphaLower,
    None,
}

/// One range of page labels starting at 0-based `start_page`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageLabelRange {
    pub start_page: usize,
    pub style: LabelStyle,
    pub prefix: String,
    pub start_number: usize,
}

fn sanitize_basename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let base = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .trim_matches(['.', ' ']);
    if base.is_empty() || base == "." || base == ".." {
        return Err("Attachment filename cannot be empty".into());
    }
    Ok(base.to_owned())
}

fn ascii_fallback(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii() && !matches!(c, '/' | '\\' | '\0') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() { "file".into() } else { s }
}

fn guess_mime(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "application/octet-stream",
    }
}

fn flate_bytes(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

fn filespec_entries(doc: &Document) -> Vec<(String, &Dictionary)> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Some(names_dict) = sub(doc, catalog, b"Names") else {
        return Vec::new();
    };
    let Some(ef_root) = sub(doc, names_dict, b"EmbeddedFiles") else {
        return Vec::new();
    };
    let mut seen = FxHashSet::default();
    if let Ok(id) = names_dict
        .get(b"EmbeddedFiles")
        .and_then(Object::as_reference)
    {
        seen.insert(id);
    }
    let mut ref_entries = Vec::new();
    collect_filespec_refs(doc, ef_root, 0, &mut seen, &mut ref_entries);
    let mut out = Vec::new();
    for (key, dict_opt) in ref_entries {
        if let Some(d) = dict_opt {
            let name = entry(doc, d, b"UF")
                .or_else(|| entry(doc, d, b"F"))
                .map(text)
                .filter(|s| !s.is_empty())
                .unwrap_or(key);
            out.push((name, d));
        }
    }
    out
}

fn collect_filespec_refs<'a>(
    doc: &'a Document,
    node: &'a Dictionary,
    depth: usize,
    seen: &mut FxHashSet<ObjectId>,
    out: &mut Vec<(String, Option<&'a Dictionary>)>,
) {
    if depth >= 32 || out.len() >= MAX_ATTACHMENTS * 2 {
        return;
    }
    for pair in list(doc, node, b"Names").as_chunks::<2>().0 {
        let key = text(follow(doc, &pair[0]));
        let val = follow(doc, &pair[1]).as_dict().ok();
        out.push((key, val));
        if out.len() >= MAX_ATTACHMENTS * 2 {
            return;
        }
    }
    for kid in list(doc, node, b"Kids") {
        if let Ok(id) = kid.as_reference()
            && seen.insert(id)
            && let Ok(child) = doc.get_dictionary(id)
        {
            collect_filespec_refs(doc, child, depth + 1, seen, out);
        }
    }
}

fn ef_stream<'a>(doc: &'a Document, spec: &'a Dictionary) -> Option<&'a Stream> {
    let ef = sub(doc, spec, b"EF")?;
    let target = entry(doc, ef, b"UF").or_else(|| entry(doc, ef, b"F"))?;
    target.as_stream().ok()
}

/// List all embedded file attachments in a PDF.
pub fn attachments(file: &Source) -> Vec<Attachment> {
    let doc = &file.doc;
    filespec_entries(doc)
        .into_iter()
        .filter_map(|(name, spec)| {
            let stream = ef_stream(doc, spec)?;
            let description = entry(doc, spec, b"Desc").map(text).unwrap_or_default();
            let size = sub(doc, &stream.dict, b"Params")
                .and_then(|p| entry(doc, p, b"Size"))
                .and_then(|o| o.as_i64().ok())
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(stream.content.len());
            let mime = entry(doc, &stream.dict, b"Subtype")
                .and_then(|o| o.as_name().ok())
                .map(|m| String::from_utf8_lossy(m).into_owned())
                .unwrap_or_default();
            Some(Attachment {
                name,
                description,
                size,
                mime,
            })
        })
        .collect()
}

/// Extract the decoded bytes of a named embedded attachment (bounded by `MAX_ATTACHMENT_BYTES`).
pub fn extract_attachment(file: &Source, name: &str) -> Result<Vec<u8>, String> {
    let doc = &file.doc;
    let (_, spec) = filespec_entries(doc)
        .into_iter()
        .find(|(n, _)| n == name)
        .ok_or_else(|| format!("Attachment “{name}” was not found"))?;
    let stream =
        ef_stream(doc, spec).ok_or_else(|| format!("Attachment “{name}” has no file data"))?;
    if stream.dict.has(b"Filter") {
        unpack_within(stream, MAX_ATTACHMENT_BYTES)
    } else if stream.content.len() > MAX_ATTACHMENT_BYTES {
        Err(crate::model::import_safety::FAR_LARGER.to_owned())
    } else {
        Ok(stream.content.clone())
    }
}

fn retain_existing_attachments(
    doc: &mut Document,
    skip_names: &FxHashSet<String>,
) -> Result<Vec<(String, ObjectId)>, String> {
    let existing: Vec<(String, Dictionary)> = {
        let mut collected = Vec::new();
        for (name, spec) in filespec_entries(doc) {
            if !skip_names.contains(&name) {
                collected.push((name, spec.clone()));
            }
        }
        collected
    };
    let mut kept = Vec::with_capacity(existing.len());
    for (name, spec) in existing {
        let id = doc.add_object(spec);
        kept.push((name, id));
    }
    Ok(kept)
}

fn write_embedded_files_tree(
    doc: &mut Document,
    mut entries: Vec<(String, ObjectId)>,
) -> Result<(), String> {
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| e.to_string())?;
    if entries.is_empty() {
        let names_ref = doc
            .get_dictionary(catalog_id)
            .ok()
            .and_then(|d| d.get(b"Names").ok())
            .and_then(|o| o.as_reference().ok());
        if let Some(nid) = names_ref {
            if let Ok(nd) = doc.get_dictionary_mut(nid) {
                nd.remove(b"EmbeddedFiles");
            }
        } else if let Ok(cat) = doc.get_dictionary_mut(catalog_id)
            && let Ok(Object::Dictionary(nd)) = cat.get_mut(b"Names")
        {
            nd.remove(b"EmbeddedFiles");
        }
        return Ok(());
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut names_arr: Vec<Object> = Vec::with_capacity(entries.len() * 2);
    for (name, spec_id) in entries {
        names_arr.push(pdf_text(&name));
        names_arr.push(Object::Reference(spec_id));
    }
    let ef_id = doc.add_object(dictionary! { "Names" => names_arr });

    let existing_names_ref = doc
        .get_dictionary(catalog_id)
        .ok()
        .and_then(|d| d.get(b"Names").ok())
        .and_then(|o| o.as_reference().ok());
    if let Some(nid) = existing_names_ref {
        doc.get_dictionary_mut(nid)
            .map_err(|e| e.to_string())?
            .set("EmbeddedFiles", ef_id);
        return Ok(());
    }
    let cat = doc
        .get_dictionary_mut(catalog_id)
        .map_err(|e| e.to_string())?;
    match cat.get_mut(b"Names") {
        Ok(Object::Dictionary(nd)) => nd.set("EmbeddedFiles", ef_id),
        _ => cat.set("Names", dictionary! { "EmbeddedFiles" => ef_id }),
    }
    Ok(())
}

/// Attach one or more files `(filename, bytes, description)` to a PDF copy.
/// Existing attachments with the same filename are replaced.
pub fn attach_files(file: &Source, items: &[(String, Vec<u8>, String)]) -> Result<Vec<u8>, String> {
    if items.is_empty() {
        return Ok(file.bytes.clone());
    }
    let mut sanitized = Vec::with_capacity(items.len());
    let mut replacing = FxHashSet::default();
    for (raw_name, data, desc) in items {
        if data.len() > MAX_ATTACHMENT_BYTES {
            return Err(format!("“{raw_name}” is larger than 64 MB"));
        }
        let clean = sanitize_basename(raw_name)?;
        replacing.insert(clean.clone());
        sanitized.push((clean, data, desc.as_str()));
    }

    let mut doc = file.copy();
    let mut entries = retain_existing_attachments(&mut doc, &replacing)?;
    if entries.len() + sanitized.len() > MAX_ATTACHMENTS {
        return Err(format!(
            "A PDF can hold at most {MAX_ATTACHMENTS} attached files here"
        ));
    }

    for (name, data, desc) in sanitized {
        let compressed = flate_bytes(data)?;
        let mime = guess_mime(&name);
        let ef_dict = dictionary! {
            "Type" => "EmbeddedFile",
            "Subtype" => Object::Name(mime.as_bytes().to_vec()),
            "Filter" => "FlateDecode",
            "Params" => dictionary! { "Size" => data.len() as i64 },
        };
        let mut ef_stream = Stream::new(ef_dict, compressed);
        ef_stream.allows_compression = false;
        let ef_id = doc.add_object(ef_stream);

        let mut spec = dictionary! {
            "Type" => "Filespec",
            "F" => Object::string_literal(ascii_fallback(&name)),
            "UF" => pdf_text(&name),
            "EF" => dictionary! { "F" => ef_id, "UF" => ef_id },
        };
        if !desc.trim().is_empty() {
            spec.set("Desc", pdf_text(desc.trim()));
        }
        let spec_id = doc.add_object(spec);
        entries.push((name, spec_id));
    }

    write_embedded_files_tree(&mut doc, entries)?;
    save(&mut doc)
}

/// Remove a named embedded file attachment from a PDF copy.
pub fn remove_attachment(file: &Source, name: &str) -> Result<Vec<u8>, String> {
    let mut doc = file.copy();
    let mut skip = FxHashSet::default();
    skip.insert(name.to_owned());
    let before = filespec_entries(&doc).len();
    let entries = retain_existing_attachments(&mut doc, &skip)?;
    if entries.len() == before {
        return Err(format!("Attachment “{name}” was not found"));
    }
    write_embedded_files_tree(&mut doc, entries)?;
    doc.prune_objects();
    save(&mut doc)
}

// ---- Page Labels (/PageLabels, ISO 32000 12.4.2) ----

fn collect_number_tree(
    doc: &Document,
    node: &Dictionary,
    depth: usize,
    seen: &mut FxHashSet<ObjectId>,
    out: &mut Vec<(usize, Dictionary)>,
) {
    if depth >= 32 || out.len() >= 10_000 {
        return;
    }
    for pair in list(doc, node, b"Nums").as_chunks::<2>().0 {
        let Some(page_idx) = follow(doc, &pair[0])
            .as_i64()
            .ok()
            .and_then(|n| usize::try_from(n).ok())
        else {
            continue;
        };
        if let Ok(dict) = follow(doc, &pair[1]).as_dict() {
            out.push((page_idx, dict.clone()));
        }
    }
    for kid in list(doc, node, b"Kids") {
        if let Ok(id) = kid.as_reference()
            && seen.insert(id)
            && let Ok(child) = doc.get_dictionary(id)
        {
            collect_number_tree(doc, child, depth + 1, seen, out);
        }
    }
}

/// Parse the `/PageLabels` number tree of a PDF into sorted ranges.
pub fn page_labels(file: &Source) -> Vec<PageLabelRange> {
    let doc = &file.doc;
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Some(tree) = sub(doc, catalog, b"PageLabels") else {
        return Vec::new();
    };
    let mut raw = Vec::new();
    let mut seen = FxHashSet::default();
    if let Ok(id) = catalog.get(b"PageLabels").and_then(Object::as_reference) {
        seen.insert(id);
    }
    collect_number_tree(doc, tree, 0, &mut seen, &mut raw);
    raw.sort_by_key(|(idx, _)| *idx);
    raw.into_iter()
        .map(|(start_page, dict)| {
            let style = match entry(doc, &dict, b"S").and_then(|o| o.as_name().ok()) {
                Some(b"D") => LabelStyle::Decimal,
                Some(b"R") => LabelStyle::RomanUpper,
                Some(b"r") => LabelStyle::RomanLower,
                Some(b"A") => LabelStyle::AlphaUpper,
                Some(b"a") => LabelStyle::AlphaLower,
                None => LabelStyle::None,
                _ => LabelStyle::Decimal,
            };
            let prefix = entry(doc, &dict, b"P").map(text).unwrap_or_default();
            let start_number = entry(doc, &dict, b"St")
                .and_then(|o| o.as_i64().ok())
                .and_then(|n| usize::try_from(n).ok())
                .filter(|&n| n >= 1)
                .unwrap_or(1);
            PageLabelRange {
                start_page,
                style,
                prefix,
                start_number,
            }
        })
        .collect()
}

/// Replace (or clear, when `ranges` is empty) the `/PageLabels` dictionary in a PDF copy.
pub fn set_page_labels(file: &Source, ranges: &[PageLabelRange]) -> Result<Vec<u8>, String> {
    let mut doc = file.copy();
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| e.to_string())?;
    if ranges.is_empty() {
        doc.get_dictionary_mut(catalog_id)
            .map_err(|e| e.to_string())?
            .remove(b"PageLabels");
        return save(&mut doc);
    }

    let count = file.page_count();
    let mut cleaned: Vec<PageLabelRange> = Vec::with_capacity(ranges.len() + 1);
    for r in ranges {
        if r.start_page >= count {
            return Err(format!(
                "Page {} is past the end of this PDF",
                r.start_page + 1
            ));
        }
        cleaned.push(PageLabelRange {
            start_page: r.start_page,
            style: r.style,
            prefix: r.prefix.clone(),
            start_number: r.start_number.max(1),
        });
    }
    cleaned.sort_by_key(|r| r.start_page);
    cleaned.dedup_by(|a, b| a.start_page == b.start_page);
    if cleaned[0].start_page > 0 {
        cleaned.insert(
            0,
            PageLabelRange {
                start_page: 0,
                style: LabelStyle::Decimal,
                prefix: String::new(),
                start_number: 1,
            },
        );
    }

    let mut nums: Vec<Object> = Vec::with_capacity(cleaned.len() * 2);
    for r in cleaned {
        let mut dict = Dictionary::new();
        match r.style {
            LabelStyle::Decimal => dict.set("S", "D"),
            LabelStyle::RomanUpper => dict.set("S", "R"),
            LabelStyle::RomanLower => dict.set("S", "r"),
            LabelStyle::AlphaUpper => dict.set("S", "A"),
            LabelStyle::AlphaLower => dict.set("S", "a"),
            LabelStyle::None => {}
        }
        if !r.prefix.is_empty() {
            dict.set("P", pdf_text(&r.prefix));
        }
        if r.start_number != 1 && r.style != LabelStyle::None {
            dict.set("St", r.start_number as i64);
        }
        nums.push((r.start_page as i64).into());
        nums.push(dict.into());
    }
    let labels_id = doc.add_object(dictionary! { "Nums" => nums });
    doc.get_dictionary_mut(catalog_id)
        .map_err(|e| e.to_string())?
        .set("PageLabels", labels_id);
    save(&mut doc)
}

fn to_roman(mut n: usize, upper: bool) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    const TABLE: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (val, sym) in TABLE {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    if upper { out } else { out.to_ascii_lowercase() }
}

/// PDF alphabetic label per ISO 32000 12.4.2: 1..26 -> A..Z, 27..52 -> AA..ZZ, etc.
fn to_pdf_alpha(n: usize, upper: bool) -> String {
    if n == 0 {
        return String::new();
    }
    let letter = ((n - 1) % 26) as u8 + if upper { b'A' } else { b'a' };
    let repeat = (n - 1) / 26 + 1;
    std::iter::repeat_n(letter as char, repeat.min(32)).collect()
}

/// Format the display label for 0-based `page_index` under `ranges`.
pub fn format_page_label(ranges: &[PageLabelRange], page_index: usize) -> String {
    let active = ranges
        .iter()
        .filter(|r| r.start_page <= page_index)
        .max_by_key(|r| r.start_page);
    let Some(r) = active else {
        return (page_index + 1).to_string();
    };
    let n = r.start_number.max(1) + (page_index - r.start_page);
    let num = match r.style {
        LabelStyle::Decimal => n.to_string(),
        LabelStyle::RomanUpper => to_roman(n, true),
        LabelStyle::RomanLower => to_roman(n, false),
        LabelStyle::AlphaUpper => to_pdf_alpha(n, true),
        LabelStyle::AlphaLower => to_pdf_alpha(n, false),
        LabelStyle::None => String::new(),
    };
    format!("{}{num}", r.prefix)
}

// ---- Non-PDF Combine converters ----

/// Convert a picture (PNG, JPEG, WebP, BMP, GIF, TIFF) into a single-page PDF sized to A4.
pub fn pdf_from_image(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!("“{name}” is larger than 64 MB"));
    }
    let dyn_img = image::load_from_memory(bytes)
        .map_err(|e| format!("“{name}” is not a readable image: {e}"))?;
    let (w, h) = (dyn_img.width(), dyn_img.height());
    if w == 0 || h == 0 || w > MAX_IMAGE_EDGE || h > MAX_IMAGE_EDGE {
        return Err(format!("“{name}” has unsupported image dimensions"));
    }
    if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
        return Err(format!("“{name}” has too many pixels to convert"));
    }

    let is_jpeg = image::guess_format(bytes).ok() == Some(image::ImageFormat::Jpeg);
    let (color_space, filter, payload) = match (is_jpeg, &dyn_img) {
        (true, image::DynamicImage::ImageLuma8(_)) => ("DeviceGray", "DCTDecode", bytes.to_vec()),
        (true, image::DynamicImage::ImageRgb8(_)) => ("DeviceRGB", "DCTDecode", bytes.to_vec()),
        _ => {
            let rgba = dyn_img.to_rgba8();
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for px in rgba.as_raw().as_chunks::<4>().0 {
                let a = f32::from(px[3]) / 255.0;
                for &c in &px[..3] {
                    rgb.push((f32::from(c) * a + 255.0 * (1.0 - a)).round() as u8);
                }
            }
            ("DeviceRGB", "FlateDecode", flate_bytes(&rgb)?)
        }
    };

    let (page_w, page_h) = if w > h {
        (841.89_f32, 595.28_f32)
    } else {
        (595.28_f32, 841.89_f32)
    };
    let margin = 24.0_f32;
    let avail_w = (page_w - margin * 2.0).max(10.0);
    let avail_h = (page_h - margin * 2.0).max(10.0);
    let scale = (avail_w / w as f32).min(avail_h / h as f32);
    let draw_w = w as f32 * scale;
    let draw_h = h as f32 * scale;
    let x = (page_w - draw_w) * 0.5;
    let y = (page_h - draw_h) * 0.5;

    let mut doc = Document::with_version("1.7");
    let img_dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => i64::from(w),
        "Height" => i64::from(h),
        "BitsPerComponent" => 8_i64,
        "ColorSpace" => color_space,
        "Filter" => filter,
    };
    let mut img_stream = Stream::new(img_dict, payload);
    img_stream.allows_compression = false;
    let img_id = doc.add_object(img_stream);

    let ops = format!("q {draw_w:.2} 0 0 {draw_h:.2} {x:.2} {y:.2} cm /Im0 Do Q\n");
    let content_id = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.0_f32.into(), 0.0_f32.into(), page_w.into(), page_h.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } },
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Count" => 1_i64,
            "Kids" => vec![Object::Reference(page_id)],
        }
        .into(),
    );
    let root = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", root);
    let info = doc.add_object(dictionary! {
        "Title" => pdf_text(name),
        "Producer" => Object::string_literal("NoteTypeSys"),
    });
    doc.trailer.set("Info", info);
    save(&mut doc)
}

fn decode_text_file(name: &str, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(format!("“{name}” is larger than 16 MB"));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return std::str::from_utf8(rest)
            .map(str::to_owned)
            .map_err(|_| format!("“{name}” is not valid UTF-8 text"));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    let nul_count = bytes.iter().take(4096).filter(|&&b| b == 0).count();
    if nul_count > 4 {
        return Err(format!("“{name}” does not look like a text file"));
    }
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| format!("“{name}” is not valid UTF-8 text"))
}

/// Convert plain text or Markdown bytes into a formatted PDF.
pub fn pdf_from_text(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let text = decode_text_file(name, bytes)?;
    let title = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let pdf = crate::engine::wordcraft::export_text_document_pdf(
        title,
        &text,
        &crate::engine::richtext::FlowMeta::default(),
        &crate::engine::pagesetup::PageSetup::default(),
        &crate::engine::wordcraft::WordDocumentData::default(),
        &crate::model::archive::NotebookAssets::default(),
    );
    if pdf.is_empty() {
        return Err(format!("“{name}” could not be converted to PDF"));
    }
    Ok(pdf)
}

/// Convert a Word (`.docx`) file into a formatted PDF.
pub fn pdf_from_docx(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_DOCX_BYTES {
        return Err(format!("“{name}” is larger than 64 MB"));
    }
    let (text, _attrs, meta, setup, word_data, assets) = crate::engine::docx::from_docx_full(bytes)
        .map_err(|e| format!("“{name}” cannot be read: {e}"))?;
    let title = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let pdf = crate::engine::wordcraft::export_text_document_pdf(
        title, &text, &meta, &setup, &word_data, &assets,
    );
    if pdf.is_empty() {
        return Err(format!("“{name}” could not be converted to PDF"));
    }
    Ok(pdf)
}

impl Source {
    /// Open a PDF, picture, plain text/Markdown, or Word (`.docx`) file for combining into one PDF.
    pub fn open_any(name: &str, bytes: Vec<u8>) -> Result<Self, String> {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "pdf" => Self::open(name, bytes),
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" => {
                let pdf = pdf_from_image(name, &bytes)?;
                Self::open(name, pdf)
            }
            "txt" | "md" | "markdown" | "csv" | "log" => {
                let pdf = pdf_from_text(name, &bytes)?;
                Self::open(name, pdf)
            }
            "docx" => {
                let pdf = pdf_from_docx(name, &bytes)?;
                Self::open(name, pdf)
            }
            _ => Err(format!(
                "“{name}” cannot be combined (use PDF, pictures, text, or .docx)"
            )),
        }
    }

    /// Open a potentially password-protected PDF (or any supported Combine format).
    pub fn open_any_locked(name: &str, bytes: Vec<u8>, password: &str) -> Result<Self, String> {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if ext == "pdf" {
            Self::open_locked(name, bytes, password)
        } else {
            Self::open_any(name, bytes)
        }
    }
}
