//! Interactive PDF AcroForm extractor, writer (with real `/AP /N` appearance streams),
//! field creator, heuristic field detector, and Fill & Sign stamper via `lopdf`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::sync::Arc;

use hayro::hayro_syntax::Pdf;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use serde::{Deserialize, Serialize};

use super::pdf_files::{entry, pdf_text, save, sub, text, unpack_within};
use super::pdf_io::{PT_PER_MM, UNICODE_FONT, add_unicode_font};
use super::pdf_layout::{add_form, hidden_words, paint_over};
use super::pdf_objects::Geometry;
use super::pdf_text::extract_spans;
use super::text_outline::{Segment, Style, layout};
use crate::model::ink::TextAlign;
use crate::model::signatures::{SignatureKind, SignaturePreset};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfFormFieldKind {
    Text,
    Checkbox,
    Choice,
    Signature,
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

/// Specification for creating a new interactive AcroForm widget on a page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewFormField {
    pub name: String,
    pub kind: PdfFormFieldKind,
    pub page_index: usize,
    pub rect_mm: [f32; 4],
    pub default_value: String,
    pub options: Vec<String>,
    pub multiline: bool,
    pub read_only: bool,
}

/// Candidate field discovered heuristically from page drawings and text layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedFormField {
    pub name: String,
    pub kind: PdfFormFieldKind,
    pub page_index: usize,
    pub rect_mm: [f32; 4],
    pub label: String,
}

/// Built-in ISO 32000 rubber stamp presets for PDF review.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RubberStampPreset {
    #[default]
    Approved,
    Draft,
    Confidential,
    Reviewed,
    Final,
    Custom,
}

impl RubberStampPreset {
    pub const ALL: [Self; 6] = [
        Self::Approved,
        Self::Draft,
        Self::Confidential,
        Self::Reviewed,
        Self::Final,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Approved => "Approved",
            Self::Draft => "Draft",
            Self::Confidential => "Confidential",
            Self::Reviewed => "Reviewed",
            Self::Final => "Final",
            Self::Custom => "Custom",
        }
    }

    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Approved => "Approved",
            Self::Draft => "Draft",
            Self::Confidential => "Confidential",
            Self::Reviewed => "Reviewed",
            Self::Final => "Final",
            Self::Custom => "Draft",
        }
    }

    pub fn default_rgb(self) -> [u8; 3] {
        match self {
            Self::Approved => [24, 128, 56],
            Self::Draft => [176, 96, 12],
            Self::Confidential => [186, 30, 30],
            Self::Reviewed => [20, 88, 178],
            Self::Final => [82, 52, 160],
            Self::Custom => [44, 62, 80],
        }
    }
}

/// Content stamped directly onto a PDF page in Fill & Sign mode.
#[derive(Debug, Clone)]
pub enum FillStampKind {
    Text {
        text: String,
        size_pt: f32,
        italic: bool,
        color_rgb: [u8; 3],
    },
    Checkmark {
        color_rgb: [u8; 3],
    },
    Cross {
        color_rgb: [u8; 3],
    },
    Signature(SignaturePreset),
    RubberStamp {
        label: String,
        subtitle: String,
        preset_name: String,
        color_rgb: [u8; 3],
        rotation_deg: f32,
    },
}

#[derive(Debug, Clone)]
pub struct FillStamp {
    pub page_index: usize,
    pub rect_mm: [f32; 4],
    pub kind: FillStampKind,
}

const PT_TO_MM: f32 = 25.4 / 72.0;
const MAX_NEW_FIELDS: usize = 500;
const MAX_DETECT_PAGES: usize = 50;
const MAX_DETECT_FIELDS: usize = 200;
const MAX_DETECT_STREAM: usize = 16 << 20;
const MAX_STAMPS: usize = 200;
const MAX_STAMP_IMAGE_DIM: u32 = 4096;

pub fn extract_acroform_fields(pdf_bytes: &[u8]) -> Result<Vec<PdfFormField>, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for AcroForm: {e}"))?;
    let pages = doc.get_pages();
    let mut fields = Vec::new();

    for (page_idx, (_page_num, page_id)) in pages.into_iter().enumerate() {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let box_pt = page_box_pt(&doc, page_dict);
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
            let Some(rect_mm) = widget_rect_mm(&doc, dict, box_pt) else {
                continue;
            };
            let Some(name) = field_name(&doc, annot_id) else {
                continue;
            };
            let Some(kind) = field_kind(&doc, annot_id) else {
                continue;
            };
            let value = field_attr(&doc, annot_id, b"V")
                .map(object_string)
                .unwrap_or_default();
            let value = if kind == PdfFormFieldKind::Checkbox {
                if value.is_empty() || value == "Off" {
                    "Off".into()
                } else {
                    "Yes".into()
                }
            } else if kind == PdfFormFieldKind::Choice {
                choice_pairs(&doc, annot_id)
                    .into_iter()
                    .find(|(export, _)| export == &value)
                    .map(|(_, display)| display)
                    .unwrap_or(value)
            } else {
                value
            };
            let options = extract_choice_options(&doc, annot_id);
            let ff = field_flags(&doc, annot_id);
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
    struct PendingUpdate {
        id: ObjectId,
        owner: ObjectId,
        value: Object,
        display_text: String,
        checkbox_state: Option<Vec<u8>>,
        synthesize_checkbox_ap: bool,
        kind: PdfFormFieldKind,
        multiline: bool,
        size_pt: [f32; 2],
    }
    let mut updates = Vec::new();
    for page_id in doc.get_pages().into_values() {
        let Ok(page) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Some(Object::Array(annots)) = entry(&doc, page, b"Annots") else {
            continue;
        };
        for annot in annots {
            let Ok(id) = annot.as_reference() else {
                continue;
            };
            let Ok(widget) = doc.get_dictionary(id) else {
                continue;
            };
            let ff = field_flags(&doc, id);
            if entry(&doc, widget, b"Subtype").and_then(|o| o.as_name().ok()) != Some(b"Widget")
                || ff & 1 != 0
            {
                continue;
            }
            let Some(name) = field_name(&doc, id) else {
                continue;
            };
            let Some(value) = values.get(&name) else {
                continue;
            };
            let Some(kind) = field_kind(&doc, id) else {
                continue;
            };
            if kind == PdfFormFieldKind::Signature {
                continue;
            }
            let Some(owner) = field_owner(&doc, id) else {
                continue;
            };
            let previous = field_attr(&doc, id, b"V")
                .map(object_string)
                .unwrap_or_default();
            let size_pt = widget_size_pt(&doc, widget).unwrap_or([100.0, 20.0]);
            let (new_value, display_text, checkbox_state, synthesize_checkbox_ap) = match kind {
                PdfFormFieldKind::Checkbox => {
                    let on = matches!(value.as_str(), "Yes" | "On" | "true" | "1");
                    let existing_on = checkbox_on_state(&doc, widget);
                    let synthesize = existing_on.is_none();
                    let state = if on {
                        existing_on.unwrap_or_else(|| b"Yes".to_vec())
                    } else {
                        b"Off".to_vec()
                    };
                    (
                        Object::Name(state.clone()),
                        String::new(),
                        Some(state),
                        synthesize,
                    )
                }
                PdfFormFieldKind::Text | PdfFormFieldKind::Choice => {
                    let export = if kind == PdfFormFieldKind::Choice {
                        choice_pairs(&doc, id)
                            .into_iter()
                            .find(|(_, display)| display == value)
                            .map(|(export, _)| export)
                            .unwrap_or_else(|| value.clone())
                    } else {
                        value.clone()
                    };
                    let has_ap = sub(&doc, widget, b"AP").is_some_and(|ap| ap.has(b"N"));
                    if previous == export && has_ap {
                        continue;
                    }
                    (pdf_text(&export), value.clone(), None, false)
                }
                PdfFormFieldKind::Signature => continue,
            };
            updates.push(PendingUpdate {
                id,
                owner,
                value: new_value,
                display_text,
                checkbox_state,
                synthesize_checkbox_ap,
                kind,
                multiline: (ff & (1 << 12)) != 0,
                size_pt,
            });
        }
    }
    if updates.is_empty() {
        return Ok(pdf_bytes.to_vec());
    }

    let mut unicode_font: Option<ObjectId> = None;
    for u in updates {
        doc.get_dictionary_mut(u.owner)
            .map_err(|e| e.to_string())?
            .set("V", u.value);
        if u.kind == PdfFormFieldKind::Choice {
            // A stale selected-index array can override the new value.
            doc.get_dictionary_mut(u.owner)
                .map_err(|e| e.to_string())?
                .remove(b"I");
        }
        match u.checkbox_state {
            Some(state) => {
                let ap = if u.synthesize_checkbox_ap {
                    let (on_id, off_id) = build_checkbox_appearances(&mut doc, u.size_pt)?;
                    let mut n = Dictionary::new();
                    n.set("Yes", on_id);
                    n.set("Off", off_id);
                    Some(dictionary! { "N" => n })
                } else {
                    None
                };
                let widget = doc.get_dictionary_mut(u.id).map_err(|e| e.to_string())?;
                widget.set("AS", Object::Name(state));
                if let Some(ap_dict) = ap {
                    widget.set("AP", ap_dict);
                }
            }
            None => {
                let font = *unicode_font.get_or_insert_with(|| add_unicode_font(&mut doc));
                let ap_id =
                    build_text_appearance(&mut doc, font, u.size_pt, &u.display_text, u.multiline)?;
                let widget = doc.get_dictionary_mut(u.id).map_err(|e| e.to_string())?;
                widget.set("AP", dictionary! { "N" => ap_id });
            }
        }
    }
    set_need_appearances(&mut doc, false)?;

    save(&mut doc).map_err(|e| format!("The PDF could not be written: {e}"))
}

/// Add new interactive AcroForm fields (`Text`, `Checkbox`, `Choice`, `Signature`) to a PDF.
pub fn add_form_fields(pdf_bytes: &[u8], new_fields: &[NewFormField]) -> Result<Vec<u8>, String> {
    if new_fields.is_empty() {
        return Ok(pdf_bytes.to_vec());
    }
    if new_fields.len() > MAX_NEW_FIELDS {
        return Err(format!("Too many form fields (limit {MAX_NEW_FIELDS})"));
    }
    let existing = extract_acroform_fields(pdf_bytes)?;
    let mut used_names: BTreeSet<String> = existing.into_iter().map(|f| f.name).collect();

    let mut doc =
        Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for field creation: {e}"))?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    if pages.is_empty() {
        return Err("PDF has no pages".into());
    }

    for f in new_fields {
        if f.name.trim().is_empty() {
            return Err("Form field name cannot be empty".into());
        }
        if f.page_index >= pages.len() {
            return Err(format!("Page index {} out of range", f.page_index));
        }
        if !valid_rect_mm(f.rect_mm) {
            return Err(format!("Invalid field rectangle for {}", f.name));
        }
    }

    let acro_ref = ensure_acroform(&mut doc)?;
    let mut unicode_font: Option<ObjectId> = None;

    for f in new_fields {
        let name = unique_name(f.name.trim(), &mut used_names);
        let page_id = pages[f.page_index];
        let box_pt = doc
            .get_dictionary(page_id)
            .map(|d| page_box_pt(&doc, d))
            .unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let rect_pt = rect_mm_to_pdf_pt(f.rect_mm, box_pt);
        let size_pt = [
            (rect_pt[2] - rect_pt[0]).abs().max(4.0),
            (rect_pt[3] - rect_pt[1]).abs().max(4.0),
        ];

        let mut ff: i64 = if f.read_only { 1 } else { 0 };
        let mut dict = dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "Rect" => rect_pt.map(Object::from).to_vec(),
            "P" => page_id,
            "F" => 4_i64,
            "T" => pdf_text(&name),
            "BS" => dictionary! { "W" => 1_i64, "S" => "S" },
            "MK" => dictionary! {
                "BC" => vec![0.45_f32.into(), 0.48_f32.into(), 0.55_f32.into()],
                "BG" => vec![1.0_f32.into(), 1.0_f32.into(), 1.0_f32.into()],
            },
        };

        match f.kind {
            PdfFormFieldKind::Text => {
                if f.multiline {
                    ff |= 1 << 12;
                }
                dict.set("FT", "Tx");
                dict.set("DA", Object::string_literal("/Helv 10 Tf 0 g"));
                dict.set("V", pdf_text(&f.default_value));
                let font = *unicode_font.get_or_insert_with(|| add_unicode_font(&mut doc));
                let ap_id =
                    build_text_appearance(&mut doc, font, size_pt, &f.default_value, f.multiline)?;
                dict.set("AP", dictionary! { "N" => ap_id });
            }
            PdfFormFieldKind::Checkbox => {
                let on = matches!(f.default_value.as_str(), "Yes" | "On" | "true" | "1");
                let state = if on { "Yes" } else { "Off" };
                let (on_id, off_id) = build_checkbox_appearances(&mut doc, size_pt)?;
                dict.set("FT", "Btn");
                dict.set("V", state);
                dict.set("AS", state);
                dict.set(
                    "AP",
                    dictionary! {
                        "N" => dictionary! { "Yes" => on_id, "Off" => off_id }
                    },
                );
            }
            PdfFormFieldKind::Choice => {
                // Combo box (dropdown) flag: bit 18 (1 << 17).
                ff |= 1 << 17;
                let opts: Vec<Object> = f.options.iter().map(|o| pdf_text(o)).collect();
                let selected = if !f.default_value.is_empty() {
                    f.default_value.clone()
                } else {
                    f.options.first().cloned().unwrap_or_default()
                };
                dict.set("FT", "Ch");
                dict.set("DA", Object::string_literal("/Helv 10 Tf 0 g"));
                dict.set("Opt", opts);
                dict.set("V", pdf_text(&selected));
                let font = *unicode_font.get_or_insert_with(|| add_unicode_font(&mut doc));
                let ap_id = build_text_appearance(&mut doc, font, size_pt, &selected, false)?;
                dict.set("AP", dictionary! { "N" => ap_id });
            }
            PdfFormFieldKind::Signature => {
                dict.set("FT", "Sig");
                let ap_id = build_signature_box_appearance(&mut doc, size_pt)?;
                dict.set("AP", dictionary! { "N" => ap_id });
            }
        }
        dict.set("Ff", ff);
        let widget_id = doc.add_object(dict);
        push_array_ref(&mut doc, page_id, b"Annots", widget_id)?;
        push_array_ref(&mut doc, acro_ref, b"Fields", widget_id)?;
    }
    set_need_appearances(&mut doc, false)?;

    save(&mut doc).map_err(|e| format!("The PDF could not be written: {e}"))
}

/// Detect likely form fields from horizontal underlines, stroked boxes, underscore runs,
/// and checkbox glyphs across up to 50 pages.
pub fn detect_form_fields(pdf_bytes: &[u8]) -> Result<Vec<DetectedFormField>, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for detection: {e}"))?;
    let existing = extract_acroform_fields(pdf_bytes).unwrap_or_default();
    let hayro_pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).ok();
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut out = Vec::new();
    let mut used_names: BTreeSet<String> = existing.iter().map(|f| f.name.clone()).collect();

    for (page_idx, page_id) in pages.into_iter().take(MAX_DETECT_PAGES).enumerate() {
        if out.len() >= MAX_DETECT_FIELDS {
            break;
        }
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let box_pt = page_box_pt(&doc, page_dict);
        let page_w_pt = (box_pt[2] - box_pt[0]).abs().max(1.0);
        let page_h_pt = (box_pt[3] - box_pt[1]).abs().max(1.0);
        let page_existing: Vec<[f32; 4]> = existing
            .iter()
            .filter(|f| f.page_index == page_idx)
            .map(|f| f.rect_mm)
            .collect();

        let spans = hayro_pdf
            .as_ref()
            .map(|pdf| extract_spans(pdf, page_idx, (0.0, 0.0)))
            .unwrap_or_default();

        // Priority flag: true = box/checkbox, false = underline/text run.
        let mut raw_cands: Vec<([f32; 4], PdfFormFieldKind, bool)> = Vec::new();

        // 1. Vector rectangles and horizontal underlines from content streams.
        let mut stream_bytes = Vec::new();
        for cid in doc.get_page_contents(page_id) {
            if stream_bytes.len() >= MAX_DETECT_STREAM {
                break;
            }
            let Ok(stream) = doc.get_object(cid).and_then(Object::as_stream) else {
                continue;
            };
            let decoded = if stream.dict.has(b"Filter") {
                unpack_within(stream, MAX_DETECT_STREAM - stream_bytes.len())
            } else {
                Ok(stream.content.clone())
            };
            if let Ok(chunk) = decoded {
                stream_bytes.extend_from_slice(&chunk);
                stream_bytes.push(b'\n');
            }
        }
        if !stream_bytes.is_empty()
            && let Ok(content) = Content::decode(&stream_bytes)
        {
            collect_path_candidates(
                &content.operations,
                box_pt,
                page_w_pt,
                page_h_pt,
                &mut raw_cands,
            );
        }

        // 2. Underscore runs and checkbox glyphs from extracted text spans.
        for sp in &spans {
            if raw_cands.len() >= MAX_DETECT_FIELDS * 2 {
                break;
            }
            let chars: Vec<char> = sp.text.chars().collect();
            // Runs of 4+ underscores.
            let mut idx = 0;
            while idx < chars.len() {
                if chars[idx] == '_' {
                    let start = idx;
                    while idx < chars.len() && chars[idx] == '_' {
                        idx += 1;
                    }
                    if idx - start >= 4 {
                        let (x0, x1) = span_slice_x_mm(sp, start, idx, chars.len());
                        let h = (sp.height_mm * 1.35).clamp(4.5, 8.0);
                        let w = (x1 - x0).max(10.0);
                        let top = (sp.y_mm - 0.5).max(0.0);
                        raw_cands.push(([x0, top, w, h], PdfFormFieldKind::Text, false));
                    }
                } else {
                    idx += 1;
                }
            }
            // Inline checkbox symbols.
            for (token, len_chars) in [("[]", 2), ("[ ]", 3), ("☐", 1), ("□", 1)] {
                for (byte_pos, _) in sp.text.match_indices(token) {
                    let start = sp.text[..byte_pos].chars().count();
                    let (x0, _) = span_slice_x_mm(sp, start, start + len_chars, chars.len());
                    let side = 4.5_f32;
                    let top = (sp.y_mm + (sp.height_mm - side) * 0.5).max(0.0);
                    raw_cands.push(([x0, top, side, side], PdfFormFieldKind::Checkbox, true));
                }
            }
        }

        // Prefer boxes/checkboxes over underlines when suppressing overlapping duplicates.
        raw_cands.sort_by_key(|c| (!c.2, (c.0[1] * 10.0) as i32, (c.0[0] * 10.0) as i32));
        let mut accepted: Vec<[f32; 4]> = Vec::new();
        for (rect, mut kind, _) in raw_cands {
            if out.len() >= MAX_DETECT_FIELDS {
                break;
            }
            if page_existing
                .iter()
                .any(|ex| overlap_ratio(rect, *ex) > 0.35)
                || accepted.iter().any(|ac| overlap_ratio(rect, *ac) > 0.45)
            {
                continue;
            }
            let label = nearest_label(&spans, rect);
            if kind == PdfFormFieldKind::Text && is_signature_label(&label) {
                kind = PdfFormFieldKind::Signature;
            }
            let slug = label_to_field_name(&label);
            let base = if slug.is_empty() {
                format!("field_p{}_{}", page_idx + 1, accepted.len() + 1)
            } else {
                slug
            };
            let name = unique_name(&base, &mut used_names);
            accepted.push(rect);
            out.push(DetectedFormField {
                name,
                kind,
                page_index: page_idx,
                rect_mm: rect,
                label,
            });
        }
    }
    Ok(out)
}

/// Stamp text, checkmarks, crosses, or signature presets directly onto PDF pages (Fill & Sign).
pub fn stamp_fill_and_sign(pdf_bytes: &[u8], stamps: &[FillStamp]) -> Result<Vec<u8>, String> {
    if stamps.is_empty() {
        return Ok(pdf_bytes.to_vec());
    }
    if stamps.len() > MAX_STAMPS {
        return Err(format!("Too many stamps (limit {MAX_STAMPS})"));
    }
    let mut doc =
        Document::load_mem(pdf_bytes).map_err(|e| format!("Load PDF for Fill and Sign: {e}"))?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut by_page: BTreeMap<usize, Vec<&FillStamp>> = BTreeMap::new();
    for st in stamps {
        if st.page_index >= pages.len() {
            return Err(format!("Page index {} out of range", st.page_index));
        }
        if !valid_rect_mm(st.rect_mm) {
            return Err("Invalid stamp rectangle".into());
        }
        by_page.entry(st.page_index).or_default().push(st);
    }

    let mut unicode_font: Option<ObjectId> = None;
    for (page_idx, page_stamps) in by_page {
        let page_id = pages[page_idx];
        let place = Geometry::read(&doc, page_id).ok_or("A page has no size")?;
        let [page_w, page_h] = place.size;
        let mut ops = Vec::new();
        let mut xobjects = Dictionary::new();
        let mut needs_font = false;
        let mut img_seq = 0usize;

        for st in page_stamps {
            let [l_mm, t_mm, w_mm, h_mm] = st.rect_mm;
            let x = l_mm * PT_PER_MM;
            let w = (w_mm * PT_PER_MM).max(1.0);
            let h = (h_mm * PT_PER_MM).max(1.0);
            let y = page_h - (t_mm + h_mm) * PT_PER_MM;
            let top = page_h - t_mm * PT_PER_MM;

            match &st.kind {
                FillStampKind::Text {
                    text: value,
                    size_pt,
                    italic,
                    color_rgb,
                } => {
                    if value.trim().is_empty() {
                        continue;
                    }
                    needs_font = true;
                    let size = size_pt.clamp(6.0, 72.0);
                    ops.push(op("q", &[]));
                    ops.push(rgb_fill(*color_rgb));
                    let style = Style {
                        family: None,
                        size_pt: size,
                        bold: false,
                        italic: *italic,
                        underline: false,
                        align: TextAlign::Left,
                        line_spacing: 1.15,
                        letter_spacing: 0.0,
                        width_mm: w_mm.max(4.0),
                    };
                    emit_outline_lines(&mut ops, &layout(value, &style), x, top, size, true);
                    ops.push(op("Q", &[]));
                }
                FillStampKind::Checkmark { color_rgb } => {
                    emit_checkmark_ops(&mut ops, [x, y, w, h], *color_rgb);
                }
                FillStampKind::Cross { color_rgb } => {
                    emit_cross_ops(&mut ops, [x, y, w, h], *color_rgb);
                }
                FillStampKind::Signature(preset) => match &preset.payload {
                    SignatureKind::Cursive { strokes } => {
                        let pw = preset.width_mm.max(1.0);
                        let ph = preset.height_mm.max(1.0);
                        let scale = (w_mm / pw).min(h_mm / ph);
                        let ox = x + (w - pw * PT_PER_MM * scale) * 0.5;
                        let oy_top = top - (h - ph * PT_PER_MM * scale) * 0.5;
                        ops.extend([op("q", &[]), op("J", &[1.0]), op("j", &[1.0])]);
                        for s in strokes {
                            if s.samples.len() < 2 {
                                continue;
                            }
                            let c = [s.color.r, s.color.g, s.color.b];
                            let lw = (s.base_width_mm * scale * PT_PER_MM).max(0.6);
                            ops.extend([rgb_stroke(c), op("w", &[lw])]);
                            let p0 = &s.samples[0];
                            ops.push(op(
                                "m",
                                &[
                                    ox + p0.x * scale * PT_PER_MM,
                                    oy_top - p0.y * scale * PT_PER_MM,
                                ],
                            ));
                            for pt in &s.samples[1..] {
                                ops.push(op(
                                    "l",
                                    &[
                                        ox + pt.x * scale * PT_PER_MM,
                                        oy_top - pt.y * scale * PT_PER_MM,
                                    ],
                                ));
                            }
                            ops.push(op("S", &[]));
                        }
                        ops.push(op("Q", &[]));
                    }
                    SignatureKind::FontGenerated {
                        text: value,
                        font_family,
                        italic,
                        color,
                    } => {
                        if value.trim().is_empty() {
                            continue;
                        }
                        needs_font = true;
                        let size = (h * 0.62).clamp(8.0, 48.0);
                        let fam = (!font_family.trim().is_empty()).then_some(font_family.as_str());
                        ops.push(op("q", &[]));
                        ops.push(rgb_fill([color.r, color.g, color.b]));
                        let style = Style {
                            family: fam,
                            size_pt: size,
                            bold: false,
                            italic: *italic,
                            underline: false,
                            align: TextAlign::Left,
                            line_spacing: 1.0,
                            letter_spacing: 0.0,
                            width_mm: w_mm.max(6.0),
                        };
                        let lines = layout(value, &style);
                        let text_top = top - ((h - size) * 0.35).max(0.0);
                        emit_outline_lines(&mut ops, &lines, x, text_top, size, true);
                        ops.push(op("Q", &[]));
                    }
                    SignatureKind::ImportedImage { png_bytes } => {
                        let img_id = embed_image_xobject(&mut doc, png_bytes)?;
                        let img_name = format!("SigImg{img_seq}");
                        img_seq += 1;
                        xobjects.set(img_name.as_bytes(), img_id);
                        ops.extend([
                            op("q", &[]),
                            op("cm", &[w, 0.0, 0.0, h, x, y]),
                            Operation::new("Do", vec![Object::Name(img_name.into_bytes())]),
                            op("Q", &[]),
                        ]);
                    }
                },
                FillStampKind::RubberStamp {
                    label,
                    subtitle,
                    preset_name,
                    color_rgb,
                    rotation_deg,
                } => {
                    let clean_label = label.trim();
                    if clean_label.is_empty() {
                        continue;
                    }
                    let pdf_name = {
                        let filtered: String = preset_name
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric())
                            .collect();
                        if filtered.is_empty() {
                            "Draft".to_owned()
                        } else {
                            filtered
                        }
                    };
                    // Build a centered, optionally rotated Form XObject `/AP /N` so Acrobat,
                    // Edge, Preview, and hayro all render the identical rubber stamp badge.
                    let angle = rotation_deg.clamp(-30.0, 30.0);
                    let rad = angle.to_radians();
                    let (sin_a, cos_a) = rad.sin_cos();
                    let pad_x = w * cos_a.abs() + h * sin_a.abs();
                    let pad_y = w * sin_a.abs() + h * cos_a.abs();
                    let bx0 = x + (w - pad_x) * 0.5;
                    let by0 = y + (h - pad_y) * 0.5;
                    let mut ap_ops = Vec::new();
                    let cx = bx0 + pad_x * 0.5;
                    let cy = by0 + pad_y * 0.5;
                    let tx = cx - (w * 0.5 * cos_a - h * 0.5 * sin_a);
                    let ty = cy - (w * 0.5 * sin_a + h * 0.5 * cos_a);
                    ap_ops.push(op("q", &[]));
                    ap_ops.push(op("cm", &[cos_a, sin_a, -sin_a, cos_a, tx, ty]));
                    ap_ops.push(rgb_stroke(*color_rgb));
                    ap_ops.push(rgb_fill(*color_rgb));
                    // Outer and inner stamp borders.
                    ap_ops.push(op("w", &[2.2]));
                    ap_ops.push(op(
                        "re",
                        &[1.1, 1.1, (w - 2.2).max(1.0), (h - 2.2).max(1.0)],
                    ));
                    ap_ops.push(op("S", &[]));
                    ap_ops.push(op("w", &[0.9]));
                    ap_ops.push(op(
                        "re",
                        &[4.0, 4.0, (w - 8.0).max(1.0), (h - 8.0).max(1.0)],
                    ));
                    ap_ops.push(op("S", &[]));

                    let has_sub = !subtitle.trim().is_empty();
                    let main_size = (h * if has_sub { 0.42 } else { 0.52 }).clamp(6.0, 42.0);
                    let upper = clean_label.to_uppercase();
                    let main_style = Style {
                        family: None,
                        size_pt: main_size,
                        bold: true,
                        italic: false,
                        underline: false,
                        align: TextAlign::Center,
                        line_spacing: 1.0,
                        letter_spacing: 0.4,
                        width_mm: (w_mm - 4.0).max(4.0),
                    };
                    let main_lines = layout(&upper, &main_style);
                    let main_top = if has_sub {
                        h * 0.80
                    } else {
                        (h + main_size * 0.85) * 0.5
                    };
                    emit_outline_lines(
                        &mut ap_ops,
                        &main_lines,
                        2.0 * PT_PER_MM,
                        main_top,
                        main_size,
                        true,
                    );
                    if has_sub {
                        let sub_size = (main_size * 0.45).clamp(5.0, 14.0);
                        let sub_style = Style {
                            family: None,
                            size_pt: sub_size,
                            bold: false,
                            italic: false,
                            underline: false,
                            align: TextAlign::Center,
                            line_spacing: 1.0,
                            letter_spacing: 0.1,
                            width_mm: (w_mm - 4.0).max(4.0),
                        };
                        let sub_lines = layout(subtitle.trim(), &sub_style);
                        emit_outline_lines(
                            &mut ap_ops,
                            &sub_lines,
                            2.0 * PT_PER_MM,
                            h * 0.34,
                            sub_size,
                            true,
                        );
                    }
                    ap_ops.push(op("Q", &[]));

                    let font = *unicode_font.get_or_insert_with(|| add_unicode_font(&mut doc));
                    let ap_res = dictionary! { "Font" => dictionary! { UNICODE_FONT => font } };
                    let mut ap_stream = Stream::new(
                        dictionary! {
                            "Type" => "XObject",
                            "Subtype" => "Form",
                            "FormType" => 1_i64,
                            "BBox" => vec![bx0.into(), by0.into(), (bx0 + pad_x).into(), (by0 + pad_y).into()],
                            "Resources" => ap_res,
                        },
                        Content { operations: ap_ops }
                            .encode()
                            .map_err(|e| e.to_string())?,
                    );
                    ap_stream.allows_compression = true;
                    let ap_id = doc.add_object(ap_stream);
                    let contents_str = if has_sub {
                        format!("{clean_label}\n{}", subtitle.trim())
                    } else {
                        clean_label.to_owned()
                    };
                    let stamp_annot = doc.add_object(dictionary! {
                        "Type" => "Annot",
                        "Subtype" => "Stamp",
                        "Rect" => vec![bx0.into(), by0.into(), (bx0 + pad_x).into(), (by0 + pad_y).into()],
                        "Name" => Object::Name(pdf_name.into_bytes()),
                        "F" => 4_i64,
                        "T" => pdf_text("NoteTypeSys"),
                        "Subj" => pdf_text(clean_label),
                        "Contents" => pdf_text(&contents_str),
                        "C" => vec![
                            (f32::from(color_rgb[0]) / 255.0).into(),
                            (f32::from(color_rgb[1]) / 255.0).into(),
                            (f32::from(color_rgb[2]) / 255.0).into(),
                        ],
                        "AP" => dictionary! { "N" => ap_id },
                        "P" => page_id,
                    });
                    push_array_ref(&mut doc, page_id, b"Annots", stamp_annot)?;
                }
            }
        }

        if ops.is_empty() {
            continue;
        }
        let mut res = Dictionary::new();
        if needs_font {
            let font = *unicode_font.get_or_insert_with(|| add_unicode_font(&mut doc));
            res.set("Font", dictionary! { UNICODE_FONT => font });
        }
        if !xobjects.is_empty() {
            res.set("XObject", xobjects);
        }
        let form = add_form(&mut doc, [page_w, page_h], res, ops)?;
        paint_over(&mut doc, page_id, form, None)?;
    }

    save(&mut doc).map_err(|e| format!("The PDF could not be written: {e}"))
}

// ---- Appearance stream & graphics helpers ----

fn op(name: &str, numbers: &[f32]) -> Operation {
    Operation::new(name, numbers.iter().map(|n| (*n).into()).collect())
}

fn rgb_fill(c: [u8; 3]) -> Operation {
    op(
        "rg",
        &[
            f32::from(c[0]) / 255.0,
            f32::from(c[1]) / 255.0,
            f32::from(c[2]) / 255.0,
        ],
    )
}

fn rgb_stroke(c: [u8; 3]) -> Operation {
    op(
        "RG",
        &[
            f32::from(c[0]) / 255.0,
            f32::from(c[1]) / 255.0,
            f32::from(c[2]) / 255.0,
        ],
    )
}

fn emit_outline_lines(
    ops: &mut Vec<Operation>,
    lines: &[super::text_outline::Line],
    origin_x_pt: f32,
    origin_top_pt: f32,
    size_pt: f32,
    include_hidden_text: bool,
) {
    let at = |x_mm: f32, y_mm: f32| {
        [
            origin_x_pt + x_mm * PT_PER_MM,
            origin_top_pt - y_mm * PT_PER_MM,
        ]
    };
    for line in lines {
        for seg in &line.outline {
            ops.push(match *seg {
                Segment::Move(x, y) => op("m", &at(x, y)),
                Segment::Line(x, y) => op("l", &at(x, y)),
                Segment::Curve(ax, ay, bx, by, x, y) => {
                    op("c", &[at(ax, ay), at(bx, by), at(x, y)].concat())
                }
                Segment::Close => op("h", &[]),
            });
        }
        if !line.outline.is_empty() {
            ops.push(op("f", &[]));
        }
        if include_hidden_text && !line.text.is_empty() {
            let start = at(line.x, line.baseline);
            hidden_words(ops, &line.text, start, size_pt, line.width * PT_PER_MM);
        }
    }
}

fn emit_checkmark_ops(ops: &mut Vec<Operation>, [x, y, w, h]: [f32; 4], color_rgb: [u8; 3]) {
    let lw = (w.min(h) * 0.14).clamp(0.8, 3.0);
    ops.extend([
        op("q", &[]),
        rgb_stroke(color_rgb),
        op("w", &[lw]),
        op("J", &[1.0]),
        op("j", &[1.0]),
        op("m", &[x + w * 0.18, y + h * 0.50]),
        op("l", &[x + w * 0.42, y + h * 0.24]),
        op("l", &[x + w * 0.84, y + h * 0.78]),
        op("S", &[]),
        op("Q", &[]),
    ]);
}

fn emit_cross_ops(ops: &mut Vec<Operation>, [x, y, w, h]: [f32; 4], color_rgb: [u8; 3]) {
    let lw = (w.min(h) * 0.14).clamp(0.8, 3.0);
    ops.extend([
        op("q", &[]),
        rgb_stroke(color_rgb),
        op("w", &[lw]),
        op("J", &[1.0]),
        op("m", &[x + w * 0.22, y + h * 0.22]),
        op("l", &[x + w * 0.78, y + h * 0.78]),
        op("m", &[x + w * 0.22, y + h * 0.78]),
        op("l", &[x + w * 0.78, y + h * 0.22]),
        op("S", &[]),
        op("Q", &[]),
    ]);
}

fn build_text_appearance(
    doc: &mut Document,
    unicode_font: ObjectId,
    [w_pt, h_pt]: [f32; 2],
    value: &str,
    multiline: bool,
) -> Result<ObjectId, String> {
    let w = w_pt.max(4.0);
    let h = h_pt.max(4.0);
    let mut ops = vec![Operation::new("BMC", vec![Object::Name(b"Tx".to_vec())])];
    ops.extend([
        op("q", &[]),
        op("re", &[1.0, 1.0, (w - 2.0).max(1.0), (h - 2.0).max(1.0)]),
        op("W", &[]),
        op("n", &[]),
    ]);
    if !value.is_empty() {
        let size = if multiline {
            (h * 0.25).clamp(7.5, 10.5)
        } else {
            (h * 0.62).clamp(7.0, 12.0)
        };
        let pad_x = 2.5_f32.min(w * 0.1);
        let style = Style {
            family: None,
            size_pt: size,
            bold: false,
            italic: false,
            underline: false,
            align: TextAlign::Left,
            line_spacing: 1.15,
            letter_spacing: 0.0,
            width_mm: ((w - pad_x * 2.0).max(4.0)) * PT_TO_MM,
        };
        let cleaned = if multiline {
            value.to_owned()
        } else {
            value.replace('\n', " ")
        };
        let lines = layout(&cleaned, &style);
        let top_pt = if multiline {
            (h - 3.0).max(size)
        } else {
            let base = lines.first().map_or(size * 0.8 * PT_TO_MM, |l| l.baseline);
            (h * 0.5 + base * PT_PER_MM - size * 0.32).clamp(size * 0.6, h - 1.0)
        };
        ops.push(rgb_fill([20, 20, 26]));
        emit_outline_lines(&mut ops, &lines, pad_x, top_pt, size, true);
    }
    ops.push(op("Q", &[]));
    ops.push(Operation::new("EMC", vec![]));
    let res = dictionary! { "Font" => dictionary! { UNICODE_FONT => unicode_font } };
    add_form(doc, [w, h], res, ops)
}

fn build_checkbox_appearances(
    doc: &mut Document,
    [w_pt, h_pt]: [f32; 2],
) -> Result<(ObjectId, ObjectId), String> {
    let w = w_pt.max(4.0);
    let h = h_pt.max(4.0);
    let mut on_ops = Vec::new();
    emit_checkmark_ops(&mut on_ops, [0.0, 0.0, w, h], [24, 34, 48]);
    let on_id = add_form(doc, [w, h], Dictionary::new(), on_ops)?;
    let off_id = add_form(doc, [w, h], Dictionary::new(), Vec::new())?;
    Ok((on_id, off_id))
}

fn build_signature_box_appearance(
    doc: &mut Document,
    [w_pt, h_pt]: [f32; 2],
) -> Result<ObjectId, String> {
    let w = w_pt.max(12.0);
    let h = h_pt.max(8.0);
    let y = (h * 0.22).max(2.0);
    let pad = (w * 0.04).clamp(2.0, 8.0);
    let ops = vec![
        op("q", &[]),
        rgb_stroke([110, 118, 130]),
        op("w", &[0.6]),
        op("m", &[pad, y]),
        op("l", &[w - pad, y]),
        op("S", &[]),
        op("Q", &[]),
    ];
    add_form(doc, [w, h], Dictionary::new(), ops)
}

fn flate_bytes(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

fn embed_image_xobject(doc: &mut Document, png_bytes: &[u8]) -> Result<ObjectId, String> {
    let img = image::load_from_memory(png_bytes)
        .map_err(|e| format!("Invalid signature image: {e}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > MAX_STAMP_IMAGE_DIM || h > MAX_STAMP_IMAGE_DIM {
        return Err("Signature image dimensions out of range".into());
    }
    let raw = img.as_raw();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    let mut alpha = Vec::with_capacity((w * h) as usize);
    let mut has_alpha = false;
    for px in raw.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
        alpha.push(px[3]);
        if px[3] < 255 {
            has_alpha = true;
        }
    }
    let mut dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => i64::from(w),
        "Height" => i64::from(h),
        "BitsPerComponent" => 8_i64,
        "ColorSpace" => "DeviceRGB",
        "Filter" => "FlateDecode",
    };
    if has_alpha {
        let smask_dict = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(w),
            "Height" => i64::from(h),
            "BitsPerComponent" => 8_i64,
            "ColorSpace" => "DeviceGray",
            "Filter" => "FlateDecode",
        };
        let mut smask = Stream::new(smask_dict, flate_bytes(&alpha)?);
        smask.allows_compression = false;
        dict.set("SMask", doc.add_object(smask));
    }
    let mut stream = Stream::new(dict, flate_bytes(&rgb)?);
    stream.allows_compression = false;
    Ok(doc.add_object(stream))
}

// ---- AcroForm structure helpers ----

fn ensure_acroform(doc: &mut Document) -> Result<ObjectId, String> {
    let root = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| e.to_string())?;
    let existing = doc
        .get_dictionary(root)
        .map_err(|e| e.to_string())?
        .get(b"AcroForm")
        .ok()
        .cloned();
    let acro_id = match existing {
        Some(Object::Reference(id)) => id,
        Some(Object::Dictionary(d)) => {
            let id = doc.add_object(d);
            doc.get_dictionary_mut(root)
                .map_err(|e| e.to_string())?
                .set("AcroForm", id);
            id
        }
        _ => {
            let id = doc.add_object(dictionary! {
                "Fields" => Vec::<Object>::new(),
                "NeedAppearances" => false,
            });
            doc.get_dictionary_mut(root)
                .map_err(|e| e.to_string())?
                .set("AcroForm", id);
            id
        }
    };
    let form = doc.get_dictionary_mut(acro_id).map_err(|e| e.to_string())?;
    if !form.has(b"Fields") {
        form.set("Fields", Vec::<Object>::new());
    }
    if !form.has(b"DR") {
        form.set(
            "DR",
            dictionary! {
                "Font" => dictionary! {
                    "Helv" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type1",
                        "BaseFont" => "Helvetica",
                    }
                }
            },
        );
    }
    if !form.has(b"DA") {
        form.set("DA", Object::string_literal("/Helv 11 Tf 0 g"));
    }
    Ok(acro_id)
}

fn set_need_appearances(doc: &mut Document, value: bool) -> Result<(), String> {
    let root = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| e.to_string())?;
    let form_ref = doc
        .get_dictionary(root)
        .ok()
        .and_then(|d| d.get(b"AcroForm").ok())
        .and_then(|o| o.as_reference().ok());
    if let Some(id) = form_ref {
        doc.get_dictionary_mut(id)
            .map_err(|e| e.to_string())?
            .set("NeedAppearances", value);
    } else if let Ok(Object::Dictionary(form)) = doc
        .get_dictionary_mut(root)
        .map_err(|e| e.to_string())?
        .get_mut(b"AcroForm")
    {
        form.set("NeedAppearances", value);
    }
    Ok(())
}

fn push_array_ref(
    doc: &mut Document,
    dict_id: ObjectId,
    key: &[u8],
    item: ObjectId,
) -> Result<(), String> {
    let existing_ref = doc
        .get_dictionary(dict_id)
        .ok()
        .and_then(|d| d.get(key).ok())
        .and_then(|o| o.as_reference().ok());
    if let Some(arr_id) = existing_ref
        && let Ok(Object::Array(arr)) = doc.get_object_mut(arr_id)
    {
        arr.push(Object::Reference(item));
        return Ok(());
    }
    let dict = doc.get_dictionary_mut(dict_id).map_err(|e| e.to_string())?;
    match dict.get_mut(key) {
        Ok(Object::Array(arr)) => arr.push(Object::Reference(item)),
        _ => dict.set(key, vec![Object::Reference(item)]),
    }
    Ok(())
}

// ---- Heuristic detection helpers ----

fn mul_mat(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn apply_pt(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn collect_path_candidates(
    ops: &[Operation],
    box_pt: [f32; 4],
    page_w: f32,
    page_h: f32,
    out: &mut Vec<([f32; 4], PdfFormFieldKind, bool)>,
) {
    let mut stack: Vec<[f32; 6]> = vec![[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]];
    let mut cur = (0.0_f32, 0.0_f32);
    let mut path_rects: Vec<[f32; 4]> = Vec::new();
    let mut path_lines: Vec<([f32; 2], [f32; 2])> = Vec::new();
    let mut saw_other = false;

    for op in ops {
        match op.operator.as_str() {
            "q" => {
                if stack.len() < 64
                    && let Some(&top) = stack.last()
                {
                    stack.push(top);
                }
            }
            "Q" => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            "cm" if op.operands.len() == 6 => {
                if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                    obj_f32(&op.operands[0]),
                    obj_f32(&op.operands[1]),
                    obj_f32(&op.operands[2]),
                    obj_f32(&op.operands[3]),
                    obj_f32(&op.operands[4]),
                    obj_f32(&op.operands[5]),
                ) && let Some(top) = stack.last_mut()
                {
                    *top = mul_mat(*top, [a, b, c, d, e, f]);
                }
            }
            "m" if op.operands.len() == 2 => {
                if let (Some(x), Some(y)) = (obj_f32(&op.operands[0]), obj_f32(&op.operands[1])) {
                    cur = apply_pt(*stack.last().unwrap(), x, y);
                }
            }
            "l" if op.operands.len() == 2 => {
                if let (Some(x), Some(y)) = (obj_f32(&op.operands[0]), obj_f32(&op.operands[1])) {
                    let next = apply_pt(*stack.last().unwrap(), x, y);
                    path_lines.push(([cur.0, cur.1], [next.0, next.1]));
                    cur = next;
                }
            }
            "re" if op.operands.len() == 4 => {
                if let (Some(x), Some(y), Some(w), Some(h)) = (
                    obj_f32(&op.operands[0]),
                    obj_f32(&op.operands[1]),
                    obj_f32(&op.operands[2]),
                    obj_f32(&op.operands[3]),
                ) {
                    let m = *stack.last().unwrap();
                    let p0 = apply_pt(m, x, y);
                    let p1 = apply_pt(m, x + w, y + h);
                    path_rects.push([
                        p0.0.min(p1.0),
                        p0.1.min(p1.1),
                        p0.0.max(p1.0),
                        p0.1.max(p1.1),
                    ]);
                }
            }
            "c" | "v" | "y" => saw_other = true,
            "S" | "s" | "B" | "B*" | "b" | "b*" => {
                for r in path_rects.drain(..) {
                    let w = r[2] - r[0];
                    let h = r[3] - r[1];
                    if (7.0..=22.0).contains(&w) && (7.0..=22.0).contains(&h) {
                        let ratio = w / h;
                        if (0.7..=1.4).contains(&ratio) {
                            out.push((
                                pdf_pt_to_rect_mm(r, box_pt),
                                PdfFormFieldKind::Checkbox,
                                true,
                            ));
                        }
                    } else if (32.0..=480.0).contains(&w)
                        && (10.0..=42.0).contains(&h)
                        && w < page_w * 0.85
                        && h < page_h * 0.2
                    {
                        out.push((pdf_pt_to_rect_mm(r, box_pt), PdfFormFieldKind::Text, true));
                    }
                }
                if !saw_other && path_lines.len() == 4 {
                    let xs = [
                        path_lines[0].0[0],
                        path_lines[0].1[0],
                        path_lines[1].1[0],
                        path_lines[2].1[0],
                    ];
                    let ys = [
                        path_lines[0].0[1],
                        path_lines[0].1[1],
                        path_lines[1].1[1],
                        path_lines[2].1[1],
                    ];
                    let x0 = xs.into_iter().fold(f32::INFINITY, f32::min);
                    let x1 = xs.into_iter().fold(f32::NEG_INFINITY, f32::max);
                    let y0 = ys.into_iter().fold(f32::INFINITY, f32::min);
                    let y1 = ys.into_iter().fold(f32::NEG_INFINITY, f32::max);
                    let (w, h) = (x1 - x0, y1 - y0);
                    let axis_aligned = path_lines
                        .iter()
                        .all(|(a, b)| (a[0] - b[0]).abs() <= 1.2 || (a[1] - b[1]).abs() <= 1.2);
                    if axis_aligned
                        && (7.0..=22.0).contains(&w)
                        && (7.0..=22.0).contains(&h)
                        && (0.7..=1.4).contains(&(w / h))
                    {
                        out.push((
                            pdf_pt_to_rect_mm([x0, y0, x1, y1], box_pt),
                            PdfFormFieldKind::Checkbox,
                            true,
                        ));
                    } else if axis_aligned
                        && (32.0..=480.0).contains(&w)
                        && (10.0..=42.0).contains(&h)
                        && w < page_w * 0.85
                    {
                        out.push((
                            pdf_pt_to_rect_mm([x0, y0, x1, y1], box_pt),
                            PdfFormFieldKind::Text,
                            true,
                        ));
                    }
                } else {
                    for (a, b) in path_lines.drain(..) {
                        let dy = (b[1] - a[1]).abs();
                        let len = (b[0] - a[0]).abs();
                        if dy <= 1.5 && (28.0..=480.0).contains(&len) && len < page_w * 0.85 {
                            let x0 = a[0].min(b[0]);
                            let x1 = a[0].max(b[0]);
                            let y_line = (a[1] + b[1]) * 0.5;
                            out.push((
                                pdf_pt_to_rect_mm([x0, y_line, x1, y_line + 14.0], box_pt),
                                PdfFormFieldKind::Text,
                                false,
                            ));
                        }
                    }
                }
                path_rects.clear();
                path_lines.clear();
                saw_other = false;
            }
            "f" | "F" | "f*" | "n" => {
                path_rects.clear();
                path_lines.clear();
                saw_other = false;
            }
            _ => {}
        }
        if out.len() >= MAX_DETECT_FIELDS * 3 {
            break;
        }
    }
}

fn span_slice_x_mm(
    sp: &crate::model::document::PdfTextSpan,
    start_char: usize,
    end_char: usize,
    total_chars: usize,
) -> (f32, f32) {
    if sp.offsets_mm.len() == total_chars + 1 && end_char <= total_chars {
        (
            sp.x_mm + sp.offsets_mm[start_char],
            sp.x_mm + sp.offsets_mm[end_char],
        )
    } else {
        let denom = total_chars.max(1) as f32;
        (
            sp.x_mm + sp.width_mm * (start_char as f32 / denom),
            sp.x_mm + sp.width_mm * (end_char as f32 / denom),
        )
    }
}

fn nearest_label(spans: &[crate::model::document::PdfTextSpan], rect: [f32; 4]) -> String {
    let [rx, ry, _, rh] = rect;
    let r_mid_y = ry + rh * 0.5;
    let mut best_left: Option<(f32, &str)> = None;
    let mut best_above: Option<(f32, &str)> = None;
    for sp in spans {
        let trimmed = sp
            .text
            .trim()
            .trim_matches(|c: char| matches!(c, '_' | '[' | ']' | '☐' | '□'));
        if trimmed.len() < 2 {
            continue;
        }
        let s_right = sp.x_mm + sp.width_mm;
        let s_mid_y = sp.y_mm + sp.height_mm * 0.5;
        if (s_mid_y - r_mid_y).abs() <= rh.max(5.0) * 0.9 && s_right <= rx + 4.0 {
            let gap = (rx - s_right).max(0.0);
            if gap <= 55.0 && best_left.is_none_or(|(d, _)| gap < d) {
                best_left = Some((gap, trimmed));
            }
        }
        let s_bottom = sp.y_mm + sp.height_mm;
        if s_bottom <= ry + 2.0 && ry - s_bottom <= 8.0 && (sp.x_mm - rx).abs() <= 20.0 {
            let gap = (ry - s_bottom).max(0.0);
            if best_above.is_none_or(|(d, _)| gap < d) {
                best_above = Some((gap, trimmed));
            }
        }
    }
    let raw = best_left.or(best_above).map(|(_, t)| t).unwrap_or("");
    raw.trim_end_matches([':', '_', '.', ' ']).trim().to_owned()
}

fn is_signature_label(label: &str) -> bool {
    let low = label.to_lowercase();
    [
        "signature",
        "signed by",
        "unterschrift",
        "firma",
        "signatur",
    ]
    .iter()
    .any(|k| low.contains(k))
}

fn label_to_field_name(label: &str) -> String {
    let mut out = String::new();
    let mut last_us = true;
    for c in label.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            last_us = false;
        } else if !last_us {
            out.push('_');
            last_us = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    out.trim_matches('_').to_owned()
}

fn unique_name(base: &str, used: &mut BTreeSet<String>) -> String {
    let clean = if base.is_empty() { "field" } else { base };
    if used.insert(clean.to_owned()) {
        return clean.to_owned();
    }
    for n in 2..10_000 {
        let cand = format!("{clean}_{n}");
        if used.insert(cand.clone()) {
            return cand;
        }
    }
    format!("{clean}_{}", used.len() + 1)
}

fn overlap_ratio(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix0 = a[0].max(b[0]);
    let iy0 = a[1].max(b[1]);
    let ix1 = (a[0] + a[2]).min(b[0] + b[2]);
    let iy1 = (a[1] + a[3]).min(b[1] + b[3]);
    let iw = (ix1 - ix0).max(0.0);
    let ih = (iy1 - iy0).max(0.0);
    let inter = iw * ih;
    let min_area = (a[2] * a[3]).min(b[2] * b[3]).max(0.001);
    inter / min_area
}

fn valid_rect_mm(r: [f32; 4]) -> bool {
    r.iter().all(|v| v.is_finite()) && r[2] > 0.0 && r[3] > 0.0 && r[2] <= 2000.0 && r[3] <= 2000.0
}

// ---- Geometry & field-tree helpers ----

fn page_box_pt(doc: &Document, dict: &lopdf::Dictionary) -> [f32; 4] {
    if let Ok(mb) = dict.get(b"MediaBox")
        && let Some((_, Object::Array(arr))) = doc.dereference(mb).ok()
        && arr.len() >= 4
        && let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            obj_f32(&arr[0]),
            obj_f32(&arr[1]),
            obj_f32(&arr[2]),
            obj_f32(&arr[3]),
        )
    {
        let min_x = x0.min(x1);
        let min_y = y0.min(y1);
        let max_x = x0.max(x1).max(min_x + 1.0);
        let max_y = y0.max(y1).max(min_y + 1.0);
        return [min_x, min_y, max_x, max_y];
    }
    [0.0, 0.0, 612.0, 792.0]
}

fn widget_rect_mm(doc: &Document, dict: &lopdf::Dictionary, box_pt: [f32; 4]) -> Option<[f32; 4]> {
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
    Some(pdf_pt_to_rect_mm([x0, y0, x1, y1], box_pt))
}

fn widget_size_pt(doc: &Document, dict: &lopdf::Dictionary) -> Option<[f32; 2]> {
    let r = dict.get(b"Rect").ok()?;
    let Object::Array(arr) = doc.dereference(r).ok()?.1 else {
        return None;
    };
    if arr.len() < 4 {
        return None;
    }
    let w = (obj_f32(&arr[2])? - obj_f32(&arr[0])?).abs().max(4.0);
    let h = (obj_f32(&arr[3])? - obj_f32(&arr[1])?).abs().max(4.0);
    Some([w, h])
}

fn pdf_pt_to_rect_mm([x0, y0, x1, y1]: [f32; 4], box_pt: [f32; 4]) -> [f32; 4] {
    let [mx0, _my0, _mx1, my1] = box_pt;
    let left = (x0.min(x1) - mx0) * PT_TO_MM;
    let top = (my1 - y0.max(y1)).max(0.0) * PT_TO_MM;
    let w = (x1 - x0).abs().max(4.0) * PT_TO_MM;
    let h = (y1 - y0).abs().max(4.0) * PT_TO_MM;
    [left, top, w, h]
}

fn rect_mm_to_pdf_pt([left, top, w, h]: [f32; 4], box_pt: [f32; 4]) -> [f32; 4] {
    let [mx0, _my0, _mx1, my1] = box_pt;
    let x0 = mx0 + left * PT_PER_MM;
    let x1 = x0 + w * PT_PER_MM;
    let y1 = my1 - top * PT_PER_MM;
    let y0 = y1 - h * PT_PER_MM;
    [x0, y0, x1, y1]
}

fn obj_f32(o: &Object) -> Option<f32> {
    match o {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(i) => Some(*i as f32),
        _ => None,
    }
}

// Bound traversal even for malformed or cyclic field trees.
fn field_chain(doc: &Document, mut id: ObjectId) -> Vec<ObjectId> {
    let mut chain = Vec::new();
    for _ in 0..64 {
        if chain.contains(&id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        chain.push(id);
        let Some(parent) = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok()) else {
            break;
        };
        id = parent;
    }
    chain
}

fn field_attr<'a>(doc: &'a Document, id: ObjectId, key: &[u8]) -> Option<&'a Object> {
    field_chain(doc, id)
        .into_iter()
        .find_map(|id| entry(doc, doc.get_dictionary(id).ok()?, key))
}

fn object_string(obj: &Object) -> String {
    if let Ok(name) = obj.as_name() {
        String::from_utf8_lossy(name).into_owned()
    } else {
        text(obj)
    }
}

fn field_owner(doc: &Document, id: ObjectId) -> Option<ObjectId> {
    field_chain(doc, id)
        .into_iter()
        .find(|&id| doc.get_dictionary(id).is_ok_and(|d| d.has(b"T")))
}

fn field_name(doc: &Document, id: ObjectId) -> Option<String> {
    let parts: Vec<_> = field_chain(doc, id)
        .into_iter()
        .rev()
        .filter_map(|id| entry(doc, doc.get_dictionary(id).ok()?, b"T"))
        .map(object_string)
        .collect();
    (!parts.is_empty()).then(|| parts.join("."))
}

fn field_flags(doc: &Document, id: ObjectId) -> i64 {
    field_attr(doc, id, b"Ff")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or_default()
}

fn field_kind(doc: &Document, id: ObjectId) -> Option<PdfFormFieldKind> {
    let flags = field_flags(doc, id);
    match field_attr(doc, id, b"FT")?.as_name().ok()? {
        b"Tx" => Some(PdfFormFieldKind::Text),
        // Radio buttons and pushbuttons are not checkboxes.
        b"Btn" if flags & ((1 << 15) | (1 << 16)) == 0 => Some(PdfFormFieldKind::Checkbox),
        // Multiselect needs an array value; the current UI is single-valued.
        b"Ch" if flags & (1 << 21) == 0 => Some(PdfFormFieldKind::Choice),
        b"Sig" => Some(PdfFormFieldKind::Signature),
        _ => None,
    }
}

fn checkbox_on_state(doc: &Document, widget: &lopdf::Dictionary) -> Option<Vec<u8>> {
    let states = sub(doc, sub(doc, widget, b"AP")?, b"N")?;
    states
        .iter()
        .find(|(key, _)| key.as_slice() != b"Off")
        .map(|(key, _)| key.clone())
}

fn choice_pairs(doc: &Document, id: ObjectId) -> Vec<(String, String)> {
    let Some(Object::Array(arr)) = field_attr(doc, id, b"Opt") else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|o| match o {
            Object::String(..) => {
                let val = text(o);
                Some((val.clone(), val))
            }
            Object::Array(pair) if pair.len() == 2 => Some((text(&pair[0]), text(&pair[1]))),
            _ => None,
        })
        .collect()
}

fn extract_choice_options(doc: &Document, id: ObjectId) -> Vec<String> {
    choice_pairs(doc, id)
        .into_iter()
        .map(|(_, display)| display)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ink::{Aabb, PenTool, RgbaColor, Stroke, StrokeSample};
    use lopdf::dictionary;

    fn blank_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let content = doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Contents" => content,
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)]
            }
            .into(),
        );
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        save(&mut doc).unwrap()
    }

    fn pdf_with_content(ops: &str) -> Vec<u8> {
        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let content = doc.add_object(Stream::new(Dictionary::new(), ops.as_bytes().to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => content,
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)]
            }
            .into(),
        );
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        save(&mut doc).unwrap()
    }

    #[test]
    fn inherited_fields_custom_checkbox_unicode_and_readonly_round_trip() {
        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let page = doc.new_object_id();
        let parent = doc.new_object_id();
        let checkbox = doc.new_object_id();
        let input = doc.new_object_id();
        let readonly = doc.new_object_id();
        let rect = || vec![10.into(), 10.into(), 100.into(), 30.into()];
        doc.objects.insert(
            parent,
            dictionary! {
                "T" => Object::string_literal("approved"), "FT" => "Btn",
                "V" => "Off", "Kids" => vec![Object::Reference(checkbox)]
            }
            .into(),
        );
        let appearances = dictionary! {"Off" => Dictionary::new(), "Accepted" => Dictionary::new()};
        doc.objects.insert(
            checkbox,
            dictionary! {
                "Subtype" => "Widget", "Parent" => parent, "Rect" => rect(),
                "AS" => "Off", "AP" => dictionary! {"N" => appearances}
            }
            .into(),
        );
        doc.objects.insert(
            input,
            dictionary! {
                "Subtype" => "Widget", "FT" => "Tx", "Rect" => rect(),
                "T" => Object::string_literal("text"), "V" => Object::string_literal("old"),
                "AP" => Dictionary::new()
            }
            .into(),
        );
        doc.objects.insert(
            readonly,
            dictionary! {
                "Subtype" => "Widget", "FT" => "Tx", "Rect" => rect(),
                "T" => Object::string_literal("locked"), "V" => Object::string_literal("keep"),
                "Ff" => 1
            }
            .into(),
        );
        doc.objects.insert(
            page,
            dictionary! {
                "Type" => "Page", "Parent" => pages,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Annots" => vec![
                    Object::Reference(checkbox),
                    Object::Reference(input),
                    Object::Reference(readonly),
                ]
            }
            .into(),
        );
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)]
            }
            .into(),
        );
        let root = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages,
            "AcroForm" => dictionary! {
                "Fields" => vec![
                    Object::Reference(parent),
                    Object::Reference(input),
                    Object::Reference(readonly),
                ]
            }
        });
        doc.trailer.set("Root", root);
        let raw = save(&mut doc).unwrap();
        let fields = extract_acroform_fields(&raw).unwrap();
        assert_eq!(fields.len(), 3);
        assert!(
            fields
                .iter()
                .find(|f| f.name == "locked")
                .unwrap()
                .read_only
        );
        let values = BTreeMap::from([
            ("approved".into(), "Yes".into()),
            ("text".into(), "Zürich العربية हिन्दी".into()),
            ("locked".into(), "overwrite".into()),
        ]);
        let saved = write_acroform_values(&raw, &values).unwrap();
        let saved_doc = Document::load_mem(&saved).unwrap();
        assert_eq!(
            saved_doc
                .get_dictionary(parent)
                .unwrap()
                .get(b"V")
                .unwrap()
                .as_name()
                .unwrap(),
            b"Accepted"
        );
        assert_eq!(
            saved_doc
                .get_dictionary(checkbox)
                .unwrap()
                .get(b"AS")
                .unwrap()
                .as_name()
                .unwrap(),
            b"Accepted"
        );
        // Filled text field now gets a real /AP /N Form XObject instead of stripping /AP.
        let input_dict = saved_doc.get_dictionary(input).unwrap();
        let ap_dict = sub(&saved_doc, input_dict, b"AP").expect("/AP dict");
        let n_stream = entry(&saved_doc, ap_dict, b"N")
            .and_then(|o| o.as_stream().ok())
            .expect("/AP /N stream");
        assert_eq!(
            n_stream.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Form"
        );
        let fields = extract_acroform_fields(&saved).unwrap();
        assert_eq!(
            fields.iter().find(|f| f.name == "approved").unwrap().value,
            "Yes"
        );
        assert_eq!(
            fields.iter().find(|f| f.name == "text").unwrap().value,
            "Zürich العربية हिन्दी"
        );
        assert_eq!(
            fields.iter().find(|f| f.name == "locked").unwrap().value,
            "keep"
        );
    }

    #[test]
    fn create_text_checkbox_choice_and_signature_fields_round_trip() {
        let base = blank_pdf();
        let new_fields = vec![
            NewFormField {
                name: "full_name".into(),
                kind: PdfFormFieldKind::Text,
                page_index: 0,
                rect_mm: [20.0, 20.0, 80.0, 10.0],
                default_value: "Ada".into(),
                options: Vec::new(),
                multiline: false,
                read_only: false,
            },
            NewFormField {
                name: "agree".into(),
                kind: PdfFormFieldKind::Checkbox,
                page_index: 0,
                rect_mm: [20.0, 40.0, 6.0, 6.0],
                default_value: "Off".into(),
                options: Vec::new(),
                multiline: false,
                read_only: false,
            },
            NewFormField {
                name: "role".into(),
                kind: PdfFormFieldKind::Choice,
                page_index: 0,
                rect_mm: [20.0, 55.0, 60.0, 9.0],
                default_value: "Editor".into(),
                options: vec!["Viewer".into(), "Editor".into(), "Owner".into()],
                multiline: false,
                read_only: false,
            },
            NewFormField {
                name: "sig".into(),
                kind: PdfFormFieldKind::Signature,
                page_index: 0,
                rect_mm: [20.0, 75.0, 70.0, 16.0],
                default_value: String::new(),
                options: Vec::new(),
                multiline: false,
                read_only: false,
            },
        ];
        let created = add_form_fields(&base, &new_fields).unwrap();
        let fields = extract_acroform_fields(&created).unwrap();
        assert_eq!(fields.len(), 4);
        assert!(
            fields
                .iter()
                .any(|f| f.kind == PdfFormFieldKind::Signature && f.name == "sig")
        );
        assert_eq!(
            fields.iter().find(|f| f.name == "role").unwrap().options,
            vec!["Viewer", "Editor", "Owner"]
        );

        let filled = write_acroform_values(
            &created,
            &BTreeMap::from([
                ("full_name".into(), "Ada Lovelace".into()),
                ("agree".into(), "Yes".into()),
                ("role".into(), "Owner".into()),
            ]),
        )
        .unwrap();
        let after = extract_acroform_fields(&filled).unwrap();
        assert_eq!(
            after.iter().find(|f| f.name == "full_name").unwrap().value,
            "Ada Lovelace"
        );
        assert_eq!(
            after.iter().find(|f| f.name == "agree").unwrap().value,
            "Yes"
        );
        assert_eq!(
            after.iter().find(|f| f.name == "role").unwrap().value,
            "Owner"
        );

        // Ensure hayro parses and renders the resulting PDF cleanly.
        let png = super::super::pdf_io::render_pdf_asset_thumb_png(filled.into(), 0, 240).unwrap();
        assert!(png.len() > 100);
    }

    #[test]
    fn detect_fields_finds_underlines_boxes_checkboxes_and_skips_existing() {
        let ops = "\
BT /F1 11 Tf 50 760 Td (Name: ____________) Tj ET
BT /F1 11 Tf 50 720 Td ([ ] Agree) Tj ET
BT /F1 11 Tf 50 680 Td (Signature:) Tj ET
0.5 w 120 678 m 280 678 l S
0.5 w 50 620 12 12 re S
0.5 w 50 570 180 22 re S";
        let raw = pdf_with_content(ops);
        let found = detect_form_fields(&raw).unwrap();
        assert!(
            found.iter().any(|f| f.kind == PdfFormFieldKind::Signature),
            "expected signature candidate: {found:?}"
        );
        assert!(
            found
                .iter()
                .filter(|f| f.kind == PdfFormFieldKind::Checkbox)
                .count()
                >= 2,
            "expected checkbox candidates: {found:?}"
        );
        assert!(
            found
                .iter()
                .filter(|f| f.kind == PdfFormFieldKind::Text)
                .count()
                >= 2,
            "expected text candidates: {found:?}"
        );

        let new_fields: Vec<NewFormField> = found
            .iter()
            .map(|d| NewFormField {
                name: d.name.clone(),
                kind: d.kind,
                page_index: d.page_index,
                rect_mm: d.rect_mm,
                default_value: String::new(),
                options: Vec::new(),
                multiline: false,
                read_only: false,
            })
            .collect();
        let with_fields = add_form_fields(&raw, &new_fields).unwrap();
        let again = detect_form_fields(&with_fields).unwrap();
        assert!(
            again.is_empty(),
            "expected no duplicates after adding: {again:?}"
        );
    }

    #[test]
    fn fill_and_sign_stamps_text_marks_and_all_signature_kinds() {
        let base = blank_pdf();
        // Cursive signature preset
        let mut s = Stroke::new(
            PenTool::BallpointPen,
            RgbaColor::rgb(20, 40, 120),
            0.5,
            vec![
                StrokeSample {
                    x: 0.0,
                    y: 8.0,
                    pressure: 0.7,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 0,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 18.0,
                    y: 2.0,
                    pressure: 0.8,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 10,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 35.0,
                    y: 9.0,
                    pressure: 0.6,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 20,
                    twist: 0.0,
                },
            ],
        );
        s.aabb = Aabb::from_rect(0.0, 2.0, 35.0, 7.0);
        let cursive = SignaturePreset::from_strokes("Cursive", vec![s]);
        let font_sig =
            SignaturePreset::from_font("Typed", "Grace Hopper", "", RgbaColor::rgb(15, 25, 90));

        // 4x2 transparent RGBA PNG signature image
        let img = image::RgbaImage::from_fn(4, 2, |x, _| {
            image::Rgba([0, 0, 0, if x % 2 == 0 { 255 } else { 0 }])
        });
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let image_sig = SignaturePreset::from_image_png("Image", png_bytes, 2.0);

        let stamps = vec![
            FillStamp {
                page_index: 0,
                rect_mm: [20.0, 20.0, 60.0, 10.0],
                kind: FillStampKind::Text {
                    text: "Approved 2026".into(),
                    size_pt: 11.0,
                    italic: false,
                    color_rgb: [20, 20, 25],
                },
            },
            FillStamp {
                page_index: 0,
                rect_mm: [20.0, 36.0, 6.0, 6.0],
                kind: FillStampKind::Checkmark {
                    color_rgb: [20, 100, 40],
                },
            },
            FillStamp {
                page_index: 0,
                rect_mm: [32.0, 36.0, 6.0, 6.0],
                kind: FillStampKind::Cross {
                    color_rgb: [150, 30, 30],
                },
            },
            FillStamp {
                page_index: 0,
                rect_mm: [20.0, 50.0, 45.0, 14.0],
                kind: FillStampKind::Signature(cursive),
            },
            FillStamp {
                page_index: 0,
                rect_mm: [20.0, 72.0, 55.0, 14.0],
                kind: FillStampKind::Signature(font_sig),
            },
            FillStamp {
                page_index: 0,
                rect_mm: [20.0, 94.0, 36.0, 18.0],
                kind: FillStampKind::Signature(image_sig),
            },
        ];
        let out = stamp_fill_and_sign(&base, &stamps).unwrap();
        let extracted = super::super::pdf_text::text_of_file(out.clone()).unwrap();
        assert!(extracted.contains("Approved"), "text layer: {extracted:?}");
        assert!(
            extracted.contains("Grace"),
            "signature text layer: {extracted:?}"
        );
        let rendered =
            super::super::pdf_io::render_pdf_asset_thumb_png(out.into(), 0, 240).unwrap();
        assert!(rendered.len() > 100);
    }

    #[test]
    fn malformed_inputs_return_errors_without_panicking() {
        assert!(extract_acroform_fields(b"not a pdf").is_err());
        assert!(detect_form_fields(b"not a pdf").is_err());
        assert!(add_form_fields(b"not a pdf", &[]).is_ok());
        let base = blank_pdf();
        assert!(
            add_form_fields(
                &base,
                &[NewFormField {
                    name: " ".into(),
                    kind: PdfFormFieldKind::Text,
                    page_index: 0,
                    rect_mm: [10.0, 10.0, 20.0, 8.0],
                    default_value: String::new(),
                    options: Vec::new(),
                    multiline: false,
                    read_only: false,
                }]
            )
            .is_err()
        );
        assert!(
            add_form_fields(
                &base,
                &[NewFormField {
                    name: "oob".into(),
                    kind: PdfFormFieldKind::Text,
                    page_index: 9,
                    rect_mm: [10.0, 10.0, 20.0, 8.0],
                    default_value: String::new(),
                    options: Vec::new(),
                    multiline: false,
                    read_only: false,
                }]
            )
            .is_err()
        );
        assert!(
            add_form_fields(
                &base,
                &[NewFormField {
                    name: "nan".into(),
                    kind: PdfFormFieldKind::Text,
                    page_index: 0,
                    rect_mm: [10.0, 10.0, f32::NAN, 8.0],
                    default_value: String::new(),
                    options: Vec::new(),
                    multiline: false,
                    read_only: false,
                }]
            )
            .is_err()
        );
        assert!(
            stamp_fill_and_sign(
                &base,
                &[FillStamp {
                    page_index: 0,
                    rect_mm: [10.0, 10.0, 0.0, 8.0],
                    kind: FillStampKind::Checkmark {
                        color_rgb: [0, 0, 0]
                    },
                }]
            )
            .is_err()
        );
    }

    #[test]
    fn rubber_stamp_emits_interoperable_stamp_annot_with_appearance() {
        let base = blank_pdf();
        let out = stamp_fill_and_sign(
            &base,
            &[FillStamp {
                page_index: 0,
                rect_mm: [40.0, 50.0, 62.0, 22.0],
                kind: FillStampKind::RubberStamp {
                    label: "Approved".into(),
                    subtitle: "2026-12-31".into(),
                    preset_name: RubberStampPreset::Approved.pdf_name().into(),
                    color_rgb: RubberStampPreset::Approved.default_rgb(),
                    rotation_deg: -12.0,
                },
            }],
        )
        .unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let page_id = *doc.get_pages().values().next().unwrap();
        let annots = doc
            .get_dictionary(page_id)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(annots.len(), 1);
        let stamp_id = annots[0].as_reference().unwrap();
        let dict = doc.get_dictionary(stamp_id).unwrap();
        assert_eq!(dict.get(b"Subtype").unwrap().as_name().unwrap(), b"Stamp");
        assert_eq!(dict.get(b"Name").unwrap().as_name().unwrap(), b"Approved");
        assert_eq!(dict.get(b"F").unwrap().as_i64().unwrap(), 4);
        let ap_n = dict
            .get(b"AP")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"N")
            .unwrap()
            .as_reference()
            .unwrap();
        let ap_stream = doc.get_object(ap_n).unwrap().as_stream().unwrap();
        assert_eq!(
            ap_stream.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Form"
        );
        let rendered =
            super::super::pdf_io::render_pdf_asset_thumb_png(out.into(), 0, 320).unwrap();
        assert!(rendered.len() > 100);
    }
}
