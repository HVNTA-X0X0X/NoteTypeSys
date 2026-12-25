//! Interactive PDF AcroForm (`/Widget`) Extractor & Writer via `lopdf`.

use std::collections::BTreeMap;

use lopdf::{Document, Object, ObjectId, StringFormat};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfFormFieldKind {
    Text,
    Checkbox,
    Choice,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfFormField {
    pub name: String,
    pub kind: PdfFormFieldKind,
    pub page_index: usize,
    pub rect_mm: [f32; 4],
    pub value: String,
    pub options: Vec<String>,
    pub read_only: bool,
}

const PT_TO_MM: f32 = 25.4 / 72.0;

pub fn extract_acroform_fields(pdf_bytes: &[u8]) -> Result<Vec<PdfFormField>, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for AcroForm: {e}"))?;
    let pages = doc.get_pages();
    let mut fields = Vec::new();

    for (page_idx, (_page_num, page_id)) in pages.into_iter().enumerate() {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let page_h_pt = page_height_pt(&doc, page_dict).unwrap_or(792.0);
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            continue;
        };
        let annots = match doc.dereference(annots_obj).ok().map(|(_, o)| o) {
            Some(Object::Array(arr)) => arr.clone(),
            _ => continue,
        };
        for annot_ref in annots {
            let Ok(annot_id) = annot_ref.as_reference() else {
                continue;
            };
            let Ok(dict) = doc.get_dictionary(annot_id) else {
                continue;
            };
            let is_widget = dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                .is_some_and(|s| s == b"Widget");
            if !is_widget {
                continue;
            }
            let Some(rect_mm) = widget_rect_mm(&doc, dict, page_h_pt) else {
                continue;
            };
            let name = resolve_field_attr_string(&doc, annot_id, b"T")
                .unwrap_or_else(|| format!("field_{page_idx}_{}", annot_id.0));
            let ft =
                resolve_field_attr_name(&doc, annot_id, b"FT").unwrap_or_else(|| "Tx".to_owned());
            let kind = match ft.as_str() {
                "Btn" => PdfFormFieldKind::Checkbox,
                "Ch" => PdfFormFieldKind::Choice,
                _ => PdfFormFieldKind::Text,
            };
            let value = resolve_field_attr_string(&doc, annot_id, b"V")
                .or_else(|| resolve_field_attr_name(&doc, annot_id, b"AS"))
                .unwrap_or_default();
            let options = extract_choice_options(&doc, annot_id);
            let ff = match dict.get(b"Ff").ok() {
                Some(Object::Integer(v)) => *v,
                _ => 0,
            };
            fields.push(PdfFormField {
                name,
                kind,
                page_index: page_idx,
                rect_mm,
                value,
                options,
                read_only: (ff & 1) != 0,
            });
        }
    }
    Ok(fields)
}

pub fn write_acroform_values(
    pdf_bytes: &[u8],
    values: &BTreeMap<String, String>,
) -> Result<Vec<u8>, String> {
    if values.is_empty() {
        return Ok(pdf_bytes.to_vec());
    }
    let mut doc =
        Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for form write: {e}"))?;
    let mut widget_updates: Vec<(ObjectId, String, PdfFormFieldKind)> = Vec::new();

    for (_page_num, page_id) in doc.get_pages() {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            continue;
        };
        let annots = match doc.dereference(annots_obj).ok().map(|(_, o)| o) {
            Some(Object::Array(arr)) => arr.clone(),
            _ => continue,
        };
        for annot_ref in annots {
            if let Ok(annot_id) = annot_ref.as_reference()
                && let Some(name) = resolve_field_attr_string(&doc, annot_id, b"T")
                && let Some(val) = values.get(&name)
            {
                let ft = resolve_field_attr_name(&doc, annot_id, b"FT")
                    .unwrap_or_else(|| "Tx".to_owned());
                let kind = match ft.as_str() {
                    "Btn" => PdfFormFieldKind::Checkbox,
                    "Ch" => PdfFormFieldKind::Choice,
                    _ => PdfFormFieldKind::Text,
                };
                widget_updates.push((annot_id, val.clone(), kind));
            }
        }
    }

    for (obj_id, val, kind) in widget_updates {
        if let Ok(dict) = doc.get_dictionary_mut(obj_id) {
            match kind {
                PdfFormFieldKind::Checkbox => {
                    let on = matches!(val.as_str(), "Yes" | "On" | "true" | "1");
                    let state = if on { b"Yes".to_vec() } else { b"Off".to_vec() };
                    dict.set("V", Object::Name(state.clone()));
                    dict.set("AS", Object::Name(state));
                }
                PdfFormFieldKind::Text | PdfFormFieldKind::Choice => {
                    dict.set("V", Object::String(val.into_bytes(), StringFormat::Literal));
                }
            }
        }
    }

    super::pdf_files::save(&mut doc).map_err(|e| format!("The PDF could not be written: {e}"))
}

fn page_height_pt(doc: &Document, dict: &lopdf::Dictionary) -> Option<f32> {
    let mb = dict.get(b"MediaBox").ok()?;
    let Object::Array(arr) = doc.dereference(mb).ok()?.1 else {
        return None;
    };
    if arr.len() < 4 {
        return None;
    }
    let y0 = obj_f32(&arr[1])?;
    let y1 = obj_f32(&arr[3])?;
    Some((y1 - y0).abs().max(1.0))
}

fn widget_rect_mm(doc: &Document, dict: &lopdf::Dictionary, page_h_pt: f32) -> Option<[f32; 4]> {
    let r = dict.get(b"Rect").ok()?;
    let Object::Array(arr) = doc.dereference(r).ok()?.1 else {
        return None;
    };
    if arr.len() < 4 {
        return None;
    }
    let x0 = obj_f32(&arr[0])?;
    let y0 = obj_f32(&arr[1])?;
    let x1 = obj_f32(&arr[2])?;
    let y1 = obj_f32(&arr[3])?;
    let left = x0.min(x1) * PT_TO_MM;
    let top = (page_h_pt - y0.max(y1)).max(0.0) * PT_TO_MM;
    let w = (x1 - x0).abs().max(4.0) * PT_TO_MM;
    let h = (y1 - y0).abs().max(4.0) * PT_TO_MM;
    Some([left, top, w, h])
}

fn obj_f32(o: &Object) -> Option<f32> {
    match o {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(i) => Some(*i as f32),
        _ => None,
    }
}

fn resolve_field_attr_string(doc: &Document, mut id: ObjectId, key: &[u8]) -> Option<String> {
    for _ in 0..8 {
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(obj) = dict.get(key) {
            if let Ok(bytes) = obj.as_str() {
                return Some(String::from_utf8_lossy(bytes).into_owned());
            }
            if let Ok(name) = obj.as_name() {
                return Some(String::from_utf8_lossy(name).into_owned());
            }
        }
        id = dict.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn resolve_field_attr_name(doc: &Document, mut id: ObjectId, key: &[u8]) -> Option<String> {
    for _ in 0..8 {
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(obj) = dict.get(key)
            && let Ok(name) = obj.as_name()
        {
            return Some(String::from_utf8_lossy(name).into_owned());
        }
        id = dict.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn extract_choice_options(doc: &Document, id: ObjectId) -> Vec<String> {
    let Ok(dict) = doc.get_dictionary(id) else {
        return Vec::new();
    };
    let Ok(opt) = dict.get(b"Opt") else {
        return Vec::new();
    };
    let Ok((_, Object::Array(arr))) = doc.dereference(opt) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        if let Ok(s) = item.as_str() {
            out.push(String::from_utf8_lossy(s).into_owned());
        } else if let Object::Array(pair) = item
            && let Some(disp) = pair.last().and_then(|o| o.as_str().ok())
        {
            out.push(String::from_utf8_lossy(disp).into_owned());
        }
    }
    out
}
