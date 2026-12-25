//! A PDF as a notebook: pages, links, outline and layers.

use super::*;

pub fn import_pdf_file_with_progress(
    path: &Path,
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
    let raw_bytes =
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

    let hayro_pdf = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        hayro::hayro_syntax::Pdf::new(std::sync::Arc::clone(&raw_bytes)).ok()
    }))
    .ok()
    .flatten();

    // Fast path for large PDFs (> 8 MiB or > 80 pages): use zero-copy hayro page geometry
    // instead of loading the entire object graph into lopdf, keeping import & open instant.
    let hayro_page_count = hayro_pdf.as_ref().map_or(0, |p| p.pages().len());
    let fast_large_path = cfg!(not(test))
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
        let doc = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Document::load_mem(&raw_bytes)
        }))
        .map_err(|_| "PDF parser encountered a malformed structure.".to_owned())?
        .map_err(|e| format!("Invalid PDF file: {e}"))?;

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
    walk_outline_siblings(doc, first_ref, obj_to_index, named, 0)
}

pub(super) fn walk_outline_siblings(
    doc: &Document,
    first: ObjectId,
    obj_to_index: &BTreeMap<ObjectId, usize>,
    named: &BTreeMap<Vec<u8>, usize>,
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
        if guard > 500 {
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
            .map(|c| walk_outline_siblings(doc, c, obj_to_index, named, depth + 1))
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
