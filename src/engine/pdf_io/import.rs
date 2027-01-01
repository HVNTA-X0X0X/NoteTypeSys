//! A PDF as a notebook: pages, links, outline and layers.

use super::*;

pub fn import_pdf_file_with_progress(
    path: &Path,
    folder_id: Option<uuid::Uuid>,
    workspace: String,
    progress: impl FnMut(usize, usize),
) -> Result<(Notebook, NotebookAssets), String> {
    import_pdf_file_with_progress_and_password(path, None, folder_id, workspace, progress)
}

pub fn import_pdf_file_with_progress_and_password(
    path: &Path,
    password: Option<&str>,
    folder_id: Option<uuid::Uuid>,
    workspace: String,
    mut progress: impl FnMut(usize, usize),
) -> Result<(Notebook, NotebookAssets), String> {
    const MAX_PDF_IMPORT_BYTES: u64 = 512 * 1024 * 1024;
    if let Ok(meta) = fs::metadata(path)
        && meta.len() > MAX_PDF_IMPORT_BYTES
    {
        return Err("PDF exceeds 512 MiB safety limit.".to_owned());
    }
    let mut raw_bytes =
        std::sync::Arc::new(fs::read(path).map_err(|e| format!("Failed to read PDF: {e}"))?);

    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported PDF")
        .to_string();

    let mut nb = Notebook::new(
        title,
        folder_id,
        CoverStyle::NoCover,
        PaperSize::Custom,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    nb.workspace = workspace;
    nb.is_pdf_document = true;
    nb.pages.clear();

    let mut hayro_pdf = if password.is_some() {
        None
    } else {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            hayro::hayro_syntax::Pdf::new(std::sync::Arc::clone(&raw_bytes)).ok()
        }))
        .ok()
        .flatten()
    };

    // Fast path for large PDFs (> 2 MiB or > 32 pages): use zero-copy hayro page geometry
    // instead of loading the entire object graph into lopdf, keeping import & open instant.
    let hayro_page_count = hayro_pdf.as_ref().map_or(0, |p| p.pages().len());
    let fast_large_path = cfg!(not(test))
        && password.is_none()
        && hayro_pdf.is_some()
        && (raw_bytes.len() > 2 * 1024 * 1024 || hayro_page_count > 32);

    if fast_large_path && let Some(ref hp) = hayro_pdf {
        let total = hp.pages().len();
        progress(0, total);
        for (idx, p) in hp.pages().iter().enumerate() {
            let (w_pt, h_pt) = p.render_dimensions();
            let (w_mm, h_mm) = if w_pt.is_finite() && h_pt.is_finite() && w_pt > 1.0 && h_pt > 1.0 {
                (w_pt * MM_PER_PT, h_pt * MM_PER_PT)
            } else {
                (210.0, 297.0)
            };
            let mut page = Page::new(PaperSize::Custom, PaperTemplate::Blank, PaperTheme::White);
            page.width_mm = w_mm;
            page.height_mm = h_mm;
            page.pdf_page_index = Some(idx);
            nb.pages.push(page);
            if idx + 1 == total || (idx + 1).is_multiple_of(16) {
                progress(idx + 1, total);
            }
        }
    } else {
        let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(pw) = password {
                let opts = lopdf::LoadOptions::with_password(pw);
                Document::load_mem_with_options(&raw_bytes, opts)
                    .map_err(|_| format!("This file {}", super::super::pdf_files::LOCKED))
            } else {
                Document::load_mem(&raw_bytes)
                    .or_else(|_| super::super::pdf_files::salvage_damaged_pdf(&raw_bytes))
            }
        }))
        .map_err(|_| "PDF parser encountered a malformed structure.".to_owned())?;
        let mut doc = loaded.map_err(|e| format!("Invalid PDF file: {e}"))?;
        if doc.is_encrypted() {
            let Some(pw) = password else {
                return Err(format!("This file {}", super::super::pdf_files::LOCKED));
            };
            if doc.decrypt(pw).is_err() {
                return Err(format!("This file {}", super::super::pdf_files::LOCKED));
            }
        }
        let _ = super::super::pdf_files::mend_doc(&mut doc, &raw_bytes);
        // Password imports are explicitly approved as unlocked notebook copies. Keep the
        // original disk file untouched, and never retain a password or unreadable ciphertext.
        if password.is_some() {
            doc.trailer.remove(b"Encrypt");
            let mut unlocked = Vec::new();
            doc.save_to(&mut unlocked)
                .map_err(|e| format!("Failed to prepare PDF copy: {e}"))?;
            raw_bytes = std::sync::Arc::new(unlocked);
            hayro_pdf = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hayro::hayro_syntax::Pdf::new(std::sync::Arc::clone(&raw_bytes)).ok()
            }))
            .ok()
            .flatten();
            if hayro_pdf.is_none() {
                return Err("The unlocked PDF cannot be drawn".to_owned());
            }
        }

        // Map PDF Page ObjectId -> 0-based page index for resolving internal links & outlines
        let pages_map: BTreeMap<u32, ObjectId> = doc.get_pages();
        let skip_eager_text = pages_map.len() > 12;
        let mut obj_to_index: BTreeMap<ObjectId, usize> = BTreeMap::new();
        for (idx, (&_page_num, &page_id)) in pages_map.iter().enumerate() {
            obj_to_index.insert(page_id, idx);
        }

        let named = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            named_destinations(&doc, &obj_to_index)
        }))
        .unwrap_or_default();
        progress(0, pages_map.len());
        for (idx, (&page_num, &page_id)) in pages_map.iter().enumerate() {
            let geometry = super::super::pdf_objects::Geometry::read(&doc, page_id)
                .ok_or_else(|| format!("Invalid dimensions on PDF page {page_num}"))?;
            let [w_pt, h_pt] = geometry.size;
            let (w_mm, h_mm) = if w_pt.is_finite() && h_pt.is_finite() && w_pt > 1.0 && h_pt > 1.0 {
                (w_pt * MM_PER_PT, h_pt * MM_PER_PT)
            } else {
                (210.0, 297.0)
            };

            let mut page = Page::new(PaperSize::Custom, PaperTemplate::Blank, PaperTheme::White);
            page.width_mm = w_mm;
            page.height_mm = h_mm;
            page.pdf_page_index = Some(idx);

            // For very large PDFs (>150 pages), skip eager per-page text extraction during import so
            // opening stays instant and memory stays bounded.
            let real_spans = if skip_eager_text {
                Vec::new()
            } else {
                hayro_pdf
                    .as_ref()
                    .and_then(|p| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            super::super::pdf_text::extract_spans(p, idx, (w_mm, h_mm))
                        }))
                        .ok()
                    })
                    .unwrap_or_default()
            };
            if !real_spans.is_empty() {
                page.pdf_text_spans = std::sync::Arc::new(real_spans);
            } else if !skip_eager_text
                && let Ok(Ok(text)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    doc.extract_text(&[page_num])
                }))
            {
                let mut cursor_y = 18.0f32;
                let spans = std::sync::Arc::make_mut(&mut page.pdf_text_spans);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        cursor_y += 4.5;
                        continue;
                    }
                    spans.push(PdfTextSpan {
                        x_mm: 16.0,
                        y_mm: cursor_y,
                        font_size_pt: 10.5,
                        text: trimmed.to_string(),
                        ..Default::default()
                    });
                    cursor_y += 5.4;
                }
            }

            // Extract interactive internal & external `/Link` annotations
            let links = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                extract_page_links(&doc, page_id, &geometry, &obj_to_index, &named)
            }))
            .unwrap_or_default();
            page.pdf_links = std::sync::Arc::new(links);

            // Extract native PDF review annotations, replies, and ReviewStatus
            let (markups, sticky_notes) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    extract_page_annotations(&doc, page_id, &geometry)
                }))
                .unwrap_or_default();
            page.text_markups = markups;
            page.sticky_notes = sticky_notes;

            nb.pages.push(page);
            progress(idx + 1, pages_map.len());
        }

        // Extract nested PDF bookmarks / Table of Contents
        nb.outline = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            extract_pdf_outline(&doc, &obj_to_index, &named)
        }))
        .unwrap_or_default();
        nb.layers =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| extract_pdf_ocgs(&doc)))
                .unwrap_or_default();
        nb.active_layer_id = nb.layers.first().map(|l| l.id);
    }

    if nb.pages.is_empty() {
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));
    }

    let mut assets = NotebookAssets::default();
    assets.files.insert_arc("source.pdf".to_string(), raw_bytes);

    Ok((nb, assets))
}

pub(super) fn extract_page_links(
    doc: &Document,
    page_id: ObjectId,
    geometry: &super::super::pdf_objects::Geometry,
    obj_to_index: &BTreeMap<ObjectId, usize>,
    named: &BTreeMap<Vec<u8>, usize>,
) -> Vec<PdfLink> {
    let mut links = Vec::new();
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return links;
    };
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return links;
    };
    let annots_arr = match annots_obj {
        Object::Array(a) => a.clone(),
        Object::Reference(r) => match doc.get_object(*r) {
            Ok(Object::Array(a)) => a.clone(),
            _ => return links,
        },
        _ => return links,
    };

    for item in annots_arr {
        let annot_dict = match item {
            Object::Dictionary(d) => d,
            Object::Reference(r) => match doc.get_dictionary(r) {
                Ok(d) => d.clone(),
                Err(_) => continue,
            },
            _ => continue,
        };

        let is_link = annot_dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            .map(|n| n == b"Link")
            .unwrap_or(false);
        if !is_link {
            continue;
        }

        let Some(rect) = annot_dict
            .get(b"Rect")
            .ok()
            .and_then(|o| o.as_array().ok())
            .and_then(|a| {
                if a.len() < 4 {
                    return None;
                }
                let f = |o: &Object| match o {
                    Object::Real(v) => *v as f32,
                    Object::Integer(v) => *v as f32,
                    _ => 0.0,
                };
                let (x0, y0) = geometry.point_mm(f(&a[0]), f(&a[1]));
                let (x1, y1) = geometry.point_mm(f(&a[2]), f(&a[3]));
                Some(Aabb {
                    min_x: x0.min(x1),
                    min_y: y0.min(y1),
                    max_x: x0.max(x1),
                    max_y: y0.max(y1),
                })
            })
        else {
            continue;
        };

        let mut target_page = None;
        let mut external_uri = None;

        if let Ok(dest) = annot_dict.get(b"Dest") {
            target_page = resolve_dest_page(doc, dest, obj_to_index, named);
        }

        if let Ok(action_obj) = annot_dict.get(b"A") {
            let action_dict = match action_obj {
                Object::Dictionary(d) => Some(d),
                Object::Reference(r) => doc.get_dictionary(*r).ok(),
                _ => None,
            };
            if let Some(ad) = action_dict {
                if let Ok(d) = ad.get(b"D") {
                    target_page =
                        target_page.or_else(|| resolve_dest_page(doc, d, obj_to_index, named));
                }
                if let Ok(uri_obj) = ad.get(b"URI")
                    && let Ok(bytes) = uri_obj.as_str()
                {
                    external_uri = Some(String::from_utf8_lossy(bytes).to_string());
                }
            }
        }

        if target_page.is_some() || external_uri.is_some() {
            links.push(PdfLink {
                rect,
                target_page_index: target_page,
                external_uri,
            });
        }
    }

    links
}

/// More annotations than any single page normally carries; protects against malformed PDFs.
const MAX_ANNOTS_PER_PAGE: usize = 2_000;

fn pdf_str_or_name(obj: &Object) -> String {
    match obj {
        Object::Name(b) => String::from_utf8_lossy(b).into_owned(),
        _ => super::super::pdf_files::text(obj),
    }
}

fn pdf_float(o: &Object) -> Option<f32> {
    match o {
        Object::Real(v) if v.is_finite() => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn parse_pdf_rect_mm(
    doc: &Document,
    dict: &Dictionary,
    geometry: &super::super::pdf_objects::Geometry,
) -> Option<[f32; 4]> {
    let arr = doc
        .dereference(dict.get(b"Rect").ok()?)
        .ok()?
        .1
        .as_array()
        .ok()?;
    if arr.len() < 4 {
        return None;
    }
    let x0 = pdf_float(&arr[0])?;
    let y0 = pdf_float(&arr[1])?;
    let x1 = pdf_float(&arr[2])?;
    let y1 = pdf_float(&arr[3])?;
    let (mx0, my0) = geometry.point_mm(x0, y0);
    let (mx1, my1) = geometry.point_mm(x1, y1);
    let r = [mx0.min(mx1), my0.min(my1), mx0.max(mx1), my0.max(my1)];
    if r.iter().all(|v| v.is_finite()) {
        Some(r)
    } else {
        None
    }
}

fn parse_pdf_quads_mm(
    doc: &Document,
    dict: &Dictionary,
    geometry: &super::super::pdf_objects::Geometry,
) -> Vec<[f32; 4]> {
    let Ok(qp_obj) = dict.get(b"QuadPoints") else {
        return Vec::new();
    };
    let Ok((_, Object::Array(arr))) = doc.dereference(qp_obj) else {
        return Vec::new();
    };
    let mut quads = Vec::new();
    for chunk in arr.as_chunks::<8>().0 {
        let mut pts = [0.0f32; 8];
        let mut ok = true;
        for (i, o) in chunk.iter().enumerate() {
            if let Some(v) = pdf_float(o) {
                pts[i] = v;
            } else {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for pair in pts.as_chunks::<2>().0 {
            let (mx, my) = geometry.point_mm(pair[0], pair[1]);
            min_x = min_x.min(mx);
            min_y = min_y.min(my);
            max_x = max_x.max(mx);
            max_y = max_y.max(my);
        }
        if min_x.is_finite()
            && min_y.is_finite()
            && max_x.is_finite()
            && max_y.is_finite()
            && min_x < max_x
            && min_y < max_y
        {
            quads.push([min_x, min_y, max_x, max_y]);
        }
    }
    quads
}

fn parse_pdf_color(doc: &Document, dict: &Dictionary) -> RgbaColor {
    let default = RgbaColor::rgb(255, 235, 120);
    let Ok(c_obj) = dict.get(b"C") else {
        return default;
    };
    let Ok((_, Object::Array(arr))) = doc.dereference(c_obj) else {
        return default;
    };
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    match arr.as_slice() {
        [r, g, b] => {
            if let (Some(r), Some(g), Some(b)) = (pdf_float(r), pdf_float(g), pdf_float(b)) {
                RgbaColor::rgb(to_u8(r), to_u8(g), to_u8(b))
            } else {
                default
            }
        }
        [gray] => pdf_float(gray)
            .map(|g| {
                let b = to_u8(g);
                RgbaColor::rgb(b, b, b)
            })
            .unwrap_or(default),
        [c, m, y, k] => {
            if let (Some(c), Some(m), Some(y), Some(k)) =
                (pdf_float(c), pdf_float(m), pdf_float(y), pdf_float(k))
            {
                let r = (1.0 - c.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0));
                let g = (1.0 - m.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0));
                let b = (1.0 - y.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0));
                RgbaColor::rgb(to_u8(r), to_u8(g), to_u8(b))
            } else {
                default
            }
        }
        _ => default,
    }
}

fn parse_pdf_date_utc(raw: &str) -> chrono::DateTime<chrono::Utc> {
    use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
    let trimmed = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return dt.with_timezone(&Utc);
    }
    let s = trimmed.strip_prefix("D:").unwrap_or(trimmed);
    let digits = |start: usize, len: usize| -> Option<u32> {
        s.get(start..start + len)?.parse::<u32>().ok()
    };
    if let (Some(year), Some(month), Some(day)) = (
        s.get(0..4).and_then(|v| v.parse::<i32>().ok()),
        digits(4, 2),
        digits(6, 2),
    ) && let Some(date) = NaiveDate::from_ymd_opt(year, month, day)
    {
        let hour = digits(8, 2).unwrap_or(0);
        let min = digits(10, 2).unwrap_or(0);
        let sec = digits(12, 2).unwrap_or(0);
        if let Some(time) = NaiveTime::from_hms_opt(hour, min, sec) {
            let naive = NaiveDateTime::new(date, time);
            let tz = s.get(14..).unwrap_or("");
            let offset_secs = match tz.as_bytes().first() {
                Some(b'+') | Some(b'-') => {
                    let sign = if tz.starts_with('-') { -1i32 } else { 1i32 };
                    let rest = &tz[1..];
                    let oh = rest
                        .get(0..2)
                        .and_then(|v| v.parse::<i32>().ok())
                        .unwrap_or(0);
                    let rest_m = rest.get(2..).unwrap_or("").trim_start_matches('\'');
                    let om = rest_m
                        .get(0..2)
                        .and_then(|v| v.parse::<i32>().ok())
                        .unwrap_or(0);
                    sign * (oh * 3600 + om * 60)
                }
                _ => 0,
            };
            if let Some(offset) = FixedOffset::east_opt(offset_secs)
                && let Some(dt) = offset.from_local_datetime(&naive).single()
            {
                return dt.with_timezone(&Utc);
            }
            return DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
        }
    }
    Utc::now()
}

fn normalize_review_state(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "accepted" => Some("Accepted"),
        "rejected" => Some("Rejected"),
        "cancelled" | "canceled" => Some("Cancelled"),
        "completed" => Some("Completed"),
        _ => None,
    }
}

pub(super) fn extract_page_annotations(
    doc: &Document,
    page_id: ObjectId,
    geometry: &super::super::pdf_objects::Geometry,
) -> (
    Vec<crate::model::ink::TextMarkup>,
    Vec<crate::model::ink::StickyNote>,
) {
    use crate::model::ink::{
        AnnotationReply, CommentEntry, StickyNote, TextMarkup, TextMarkupKind,
    };

    let mut markups: Vec<TextMarkup> = Vec::new();
    let mut notes: Vec<StickyNote> = Vec::new();
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return (markups, notes);
    };
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return (markups, notes);
    };
    let annots_arr = match annots_obj {
        Object::Array(a) => a.clone(),
        Object::Reference(r) => match doc.get_object(*r) {
            Ok(Object::Array(a)) => a.clone(),
            _ => return (markups, notes),
        },
        _ => return (markups, notes),
    };

    struct RawAnnot {
        obj_id: Option<ObjectId>,
        dict: Dictionary,
        irt: Option<ObjectId>,
    }

    let mut items: Vec<RawAnnot> = Vec::new();
    let mut id_to_raw_idx: HashMap<ObjectId, usize> = HashMap::default();
    for entry in annots_arr.into_iter().take(MAX_ANNOTS_PER_PAGE) {
        let (obj_id, dict) = match entry {
            Object::Dictionary(d) => (None, d),
            Object::Reference(r) => match doc.get_dictionary(r) {
                Ok(d) => (Some(r), d.clone()),
                Err(_) => continue,
            },
            _ => continue,
        };
        let irt = dict.get(b"IRT").ok().and_then(|o| o.as_reference().ok());
        let raw_idx = items.len();
        if let Some(id) = obj_id {
            id_to_raw_idx.insert(id, raw_idx);
        }
        items.push(RawAnnot { obj_id, dict, irt });
    }

    enum RootSlot {
        Markup(usize),
        Note(usize),
    }
    let mut raw_to_root: HashMap<usize, RootSlot> = HashMap::default();

    // Pass 1: materialize top-level text markups and sticky notes.
    for (idx, item) in items.iter().enumerate() {
        if item.irt.is_some() {
            continue;
        }
        let subtype = item
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            .unwrap_or(&[]);
        let markup_kind = match subtype {
            b"Highlight" => Some(TextMarkupKind::Highlight),
            b"Underline" => Some(TextMarkupKind::Underline),
            b"StrikeOut" => Some(TextMarkupKind::Strikeout),
            b"Squiggly" => Some(TextMarkupKind::Squiggly),
            _ => None,
        };
        let id = item
            .dict
            .get(b"NM")
            .ok()
            .map(pdf_str_or_name)
            .and_then(|s| uuid::Uuid::parse_str(s.trim()).ok())
            .unwrap_or_else(uuid::Uuid::new_v4);
        let color = parse_pdf_color(doc, &item.dict);
        let contents = item
            .dict
            .get(b"Contents")
            .ok()
            .map(pdf_str_or_name)
            .unwrap_or_default();

        if let Some(kind) = markup_kind {
            let mut quads_mm = parse_pdf_quads_mm(doc, &item.dict, geometry);
            if quads_mm.is_empty()
                && let Some(r) = parse_pdf_rect_mm(doc, &item.dict, geometry)
                && r[0] < r[2]
                && r[1] < r[3]
            {
                quads_mm.push(r);
            }
            if quads_mm.is_empty() {
                continue;
            }
            let opacity = item
                .dict
                .get(b"CA")
                .ok()
                .and_then(pdf_float)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let author = item
                .dict
                .get(b"T")
                .ok()
                .map(pdf_str_or_name)
                .unwrap_or_default();
            let date_raw = item
                .dict
                .get(b"M")
                .or_else(|_| item.dict.get(b"CreationDate"))
                .ok()
                .map(pdf_str_or_name)
                .unwrap_or_default();
            let slot = markups.len();
            markups.push(TextMarkup {
                id,
                kind,
                quads_mm,
                color,
                opacity,
                text_excerpt: String::new(),
                note: contents,
                author,
                created_at: parse_pdf_date_utc(&date_raw),
                replies: Vec::new(),
                layer_id: None,
                custom_fields: std::collections::HashMap::new(),
            });
            raw_to_root.insert(idx, RootSlot::Markup(slot));
        } else if subtype == b"Text" {
            let Some(r) = parse_pdf_rect_mm(doc, &item.dict, geometry) else {
                continue;
            };
            let title = item
                .dict
                .get(b"Subj")
                .ok()
                .map(pdf_str_or_name)
                .unwrap_or_default();
            let slot = notes.len();
            notes.push(StickyNote {
                id,
                x: r[0],
                y: r[1],
                width: (r[2] - r[0]).max(48.0),
                height: (r[3] - r[1]).max(32.0),
                color,
                title,
                text: contents,
                collapsed: false,
                comments: Vec::new(),
                strokes: Vec::new(),
                layer_id: None,
                locked: false,
            });
            raw_to_root.insert(idx, RootSlot::Note(slot));
        }
    }

    // Pass 2: attach replies and ReviewStatus entries to their root annotation (cycle-guarded).
    for (idx, item) in items.iter().enumerate() {
        let Some(mut parent_id) = item.irt else {
            continue;
        };
        let mut seen = HashSet::default();
        if let Some(self_id) = item.obj_id {
            seen.insert(self_id);
        }
        let mut root_slot = None;
        for _ in 0..32 {
            if !seen.insert(parent_id) {
                break;
            }
            let Some(&p_idx) = id_to_raw_idx.get(&parent_id) else {
                break;
            };
            if let Some(slot) = raw_to_root.get(&p_idx) {
                root_slot = Some(match slot {
                    RootSlot::Markup(i) => RootSlot::Markup(*i),
                    RootSlot::Note(i) => RootSlot::Note(*i),
                });
                break;
            }
            let Some(next_irt) = items[p_idx].irt else {
                break;
            };
            parent_id = next_irt;
        }
        let Some(slot) = root_slot else {
            continue;
        };

        let state_model = item
            .dict
            .get(b"StateModel")
            .ok()
            .map(pdf_str_or_name)
            .unwrap_or_default();
        let state_val = item
            .dict
            .get(b"State")
            .ok()
            .map(pdf_str_or_name)
            .unwrap_or_default();
        if state_model.eq_ignore_ascii_case("review")
            && let Some(normalized) = normalize_review_state(&state_val)
        {
            if let RootSlot::Markup(mi) = slot {
                markups[mi]
                    .custom_fields
                    .insert("ReviewStatus".to_owned(), normalized.to_owned());
            }
            continue;
        }

        let body = item
            .dict
            .get(b"Contents")
            .ok()
            .map(pdf_str_or_name)
            .unwrap_or_default();
        if body.trim().is_empty() {
            continue;
        }
        let reply_id = item
            .dict
            .get(b"NM")
            .ok()
            .map(pdf_str_or_name)
            .and_then(|s| uuid::Uuid::parse_str(s.trim()).ok())
            .unwrap_or_else(uuid::Uuid::new_v4);
        let author = item
            .dict
            .get(b"T")
            .ok()
            .map(pdf_str_or_name)
            .unwrap_or_default();
        let date_raw = item
            .dict
            .get(b"M")
            .or_else(|_| item.dict.get(b"CreationDate"))
            .ok()
            .map(pdf_str_or_name)
            .unwrap_or_default();
        let created_at = parse_pdf_date_utc(&date_raw);
        let _ = idx;
        match slot {
            RootSlot::Markup(mi) => markups[mi].replies.push(AnnotationReply {
                id: reply_id,
                author,
                body,
                created_at,
            }),
            RootSlot::Note(ni) => notes[ni].comments.push(CommentEntry {
                id: reply_id,
                author,
                body,
                timestamp: created_at.to_rfc3339(),
            }),
        }
    }

    for m in &mut markups {
        m.replies.sort_by_key(|r| r.created_at);
    }
    for n in &mut notes {
        n.comments.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));
    }
    (markups, notes)
}

pub(super) fn named_destinations(
    doc: &Document,
    pages: &BTreeMap<ObjectId, usize>,
) -> BTreeMap<Vec<u8>, usize> {
    let mut result = BTreeMap::new();
    let Ok(cat) = doc.catalog() else {
        return result;
    };
    if let Ok(dict) = cat
        .get(b"Dests")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict())
    {
        for (key, dest) in dict {
            if let Some(p) = resolve_dest_page(doc, dest, pages, &result) {
                result.insert(key.clone(), p);
            }
        }
    }
    let root = cat
        .get(b"Names")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict())
        .and_then(|d| d.get(b"Dests"));
    let mut pending: Vec<_> = root.into_iter().collect();
    let mut seen = HashSet::default();
    while let Some(node) = pending.pop() {
        let Ok((id, object)) = doc.dereference(node) else {
            continue;
        };
        if id.is_some_and(|id| !seen.insert(id)) {
            continue;
        }
        let Ok(dict) = object.as_dict() else { continue };
        if let Ok(names) = dict
            .get(b"Names")
            .and_then(|o| doc.dereference(o))
            .and_then(|(_, o)| o.as_array())
        {
            for pair in names.as_chunks::<2>().0 {
                if let Ok(key) = pair[0].as_str()
                    && let Some(p) = resolve_dest_page(doc, &pair[1], pages, &result)
                {
                    result.insert(key.to_vec(), p);
                }
            }
        }
        if let Ok(kids) = dict.get(b"Kids").and_then(Object::as_array) {
            pending.extend(kids);
        }
    }
    result
}

pub(super) fn resolve_dest_page(
    doc: &Document,
    dest: &Object,
    obj_to_index: &BTreeMap<ObjectId, usize>,
    named: &BTreeMap<Vec<u8>, usize>,
) -> Option<usize> {
    let mut value = doc.dereference(dest).ok()?.1;
    if let Object::Dictionary(dict) = value {
        value = doc.dereference(dict.get(b"D").ok()?).ok()?.1;
    }
    let arr = match value {
        Object::String(name, _) | Object::Name(name) => return named.get(name).copied(),
        Object::Array(a) => a,
        _ => return None,
    };
    match arr.first()? {
        Object::Reference(page_ref) => obj_to_index.get(page_ref).copied(),
        Object::Integer(i) => usize::try_from(*i).ok(),
        _ => None,
    }
}

pub(super) fn decode_ocg_name(bytes: &[u8]) -> String {
    if bytes.starts_with(b"\xFE\xFF") && bytes.len() >= 2 {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).to_string()
    }
}

pub(super) fn extract_pdf_ocgs(doc: &Document) -> Vec<crate::model::layers::DocLayer> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(oc_obj) = catalog.get(b"OCProperties") else {
        return Vec::new();
    };
    let oc_dict = match oc_obj {
        Object::Reference(id) => match doc.get_dictionary(*id) {
            Ok(d) => d,
            Err(_) => return Vec::new(),
        },
        Object::Dictionary(d) => d,
        _ => return Vec::new(),
    };
    let mut base_on = true;
    let mut on_ids: HashSet<ObjectId> = HashSet::default();
    let mut off_ids: HashSet<ObjectId> = HashSet::default();
    if let Ok(d_obj) = oc_dict.get(b"D") {
        let d_dict = match d_obj {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(d) = d_dict {
            if let Ok(bs) = d.get(b"BaseState").and_then(|o| o.as_name()) {
                base_on = bs != b"OFF";
            }
            if let Ok(arr) = d.get(b"ON").and_then(|o| o.as_array()) {
                for item in arr {
                    if let Ok(id) = item.as_reference() {
                        on_ids.insert(id);
                    }
                }
            }
            if let Ok(arr) = d.get(b"OFF").and_then(|o| o.as_array()) {
                for item in arr {
                    if let Ok(id) = item.as_reference() {
                        off_ids.insert(id);
                    }
                }
            }
        }
    }
    let Ok(ocgs_arr) = oc_dict.get(b"OCGs").and_then(|o| o.as_array()) else {
        return Vec::new();
    };
    let mut layers = Vec::new();
    for item in ocgs_arr {
        if let Ok(id) = item.as_reference()
            && let Ok(dict) = doc.get_dictionary(id)
        {
            let name = dict
                .get(b"Name")
                .ok()
                .and_then(|o| o.as_str().ok())
                .map(decode_ocg_name)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Layer {}", layers.len() + 1));
            let visible = if off_ids.contains(&id) {
                false
            } else if on_ids.contains(&id) {
                true
            } else {
                base_on
            };
            let mut layer = crate::model::layers::DocLayer::new(name);
            layer.visible = visible;
            layers.push(layer);
        }
    }
    layers
}

pub(super) fn extract_pdf_outline(
    doc: &Document,
    obj_to_index: &BTreeMap<ObjectId, usize>,
    named: &BTreeMap<Vec<u8>, usize>,
) -> Vec<OutlineItem> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(outlines_ref) = catalog.get(b"Outlines").and_then(Object::as_reference) else {
        return Vec::new();
    };
    let Ok(outlines_dict) = doc.get_dictionary(outlines_ref) else {
        return Vec::new();
    };
    let Ok(first_ref) = outlines_dict.get(b"First").and_then(Object::as_reference) else {
        return Vec::new();
    };
    walk_outline_siblings(
        doc,
        first_ref,
        obj_to_index,
        named,
        &mut HashSet::default(),
        0,
    )
}

/// More entries than the largest books have.
const MAX_OUTLINE: usize = 100_000;

/// `seen` has the entries of the whole outline, because a damaged one can lead back into itself.
fn walk_outline_siblings(
    doc: &Document,
    first: ObjectId,
    obj_to_index: &BTreeMap<ObjectId, usize>,
    named: &BTreeMap<Vec<u8>, usize>,
    seen: &mut HashSet<ObjectId>,
    depth: usize,
) -> Vec<OutlineItem> {
    if depth > 6 {
        return Vec::new();
    }
    let mut items = Vec::new();
    let mut current = Some(first);
    let mut guard = 0usize;

    while let Some(id) = current {
        guard += 1;
        if guard > 500 || seen.len() >= MAX_OUTLINE || !seen.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        let title = dict
            .get(b"Title")
            .ok()
            .and_then(|o| o.as_str().ok())
            .map(|b| String::from_utf8_lossy(b).to_string())
            .unwrap_or_else(|| "Section".to_string());

        let mut page_index = 0usize;
        if let Ok(dest) = dict.get(b"Dest")
            && let Some(p) = resolve_dest_page(doc, dest, obj_to_index, named)
        {
            page_index = p;
        } else if let Ok(action_obj) = dict.get(b"A") {
            let ad = match action_obj {
                Object::Dictionary(d) => Some(d),
                Object::Reference(r) => doc.get_dictionary(*r).ok(),
                _ => None,
            };
            if let Some(d) = ad
                && let Ok(dest) = d.get(b"D")
                && let Some(p) = resolve_dest_page(doc, dest, obj_to_index, named)
            {
                page_index = p;
            }
        }

        let children = dict
            .get(b"First")
            .ok()
            .and_then(|o| o.as_reference().ok())
            .map(|c| walk_outline_siblings(doc, c, obj_to_index, named, seen, depth + 1))
            .unwrap_or_default();

        items.push(OutlineItem {
            title,
            page_index,
            children,
        });

        current = dict.get(b"Next").ok().and_then(|o| o.as_reference().ok());
    }

    items
}
