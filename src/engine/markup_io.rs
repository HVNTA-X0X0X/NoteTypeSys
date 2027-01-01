//! Unified Markup List aggregator, filter/sort/group/custom-column engine,
//! annotation reply helper, apply-to-multiple-pages, CSV export/import, and Adobe XFDF export/import.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use chrono::Utc;
use uuid::Uuid;

use crate::model::document::{Notebook, Page};
use crate::model::ink::{
    AnnotationReply, CommentEntry, RgbaColor, ShapeKind, StickyNote, TextBox, TextMarkup,
    TextMarkupKind, VectorShape,
};

const MM_TO_PT: f32 = 72.0 / 25.4;
const PT_TO_MM: f32 = 25.4 / 72.0;

#[derive(Debug, Clone)]
pub struct MarkupRow {
    pub id: Uuid,
    pub page_index: usize,
    pub page_number: usize,
    pub kind_label: String,
    pub subject: String,
    pub contents: String,
    pub author: String,
    pub color_hex: String,
    pub opacity: f32,
    pub reply_count: usize,
    pub numeric_value: Option<f64>,
    pub custom_fields: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkupSortField {
    #[default]
    Page,
    Kind,
    Author,
    Color,
    Subject,
    NumericValue,
    Replies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkupGroupBy {
    #[default]
    None,
    Page,
    Kind,
    Author,
    Color,
}

#[derive(Debug, Clone, Default)]
pub struct MarkupQuery {
    pub search: String,
    pub kind_filter: Option<String>,
    pub author_filter: Option<String>,
    pub color_filter: Option<String>,
    pub sort_by: MarkupSortField,
    pub descending: bool,
    pub group_by: MarkupGroupBy,
}

#[derive(Debug, Clone, Default)]
pub struct MarkupAggregations {
    pub count: usize,
    pub reply_total: usize,
    pub numeric_sum: f64,
    pub numeric_avg: Option<f64>,
    pub custom_numeric_sums: HashMap<String, f64>,
}

fn color_to_hex(c: RgbaColor) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn shape_metric(sh: &VectorShape) -> Option<f64> {
    if sh.points.len() < 2 {
        return None;
    }
    match sh.kind {
        ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Polyline => {
            let mut sum = 0.0f64;
            for w in sh.points.windows(2) {
                let (dx, dy) = ((w[1].0 - w[0].0) as f64, (w[1].1 - w[0].1) as f64);
                sum += (dx * dx + dy * dy).sqrt();
            }
            Some(sum)
        }
        ShapeKind::Rectangle
        | ShapeKind::CloudedRectangle
        | ShapeKind::Ellipse
        | ShapeKind::Circle => {
            let (a, b) = (sh.points[0], sh.points[1]);
            Some(((b.0 - a.0).abs() as f64) * ((b.1 - a.1).abs() as f64))
        }
        _ => None,
    }
}

pub fn collect_markup_rows(notebook: &Notebook) -> Vec<MarkupRow> {
    let mut rows = Vec::new();
    for (p_idx, page) in notebook.pages.iter().enumerate() {
        let p_num = p_idx + 1;
        for tm in &page.text_markups {
            let excerpt = if tm.note.is_empty() {
                tm.text_excerpt.clone()
            } else {
                format!("{} — {}", tm.text_excerpt, tm.note)
            };
            rows.push(MarkupRow {
                id: tm.id,
                page_index: p_idx,
                page_number: p_num,
                kind_label: tm.kind.label().to_string(),
                subject: format!("Text {}", tm.kind.label()),
                contents: excerpt.trim().to_string(),
                author: tm.author.clone(),
                color_hex: color_to_hex(tm.color),
                opacity: tm.opacity,
                reply_count: tm.replies.len(),
                numeric_value: None,
                custom_fields: tm.custom_fields.clone(),
            });
        }
        for sh in &page.shapes {
            rows.push(MarkupRow {
                id: sh.id,
                page_index: p_idx,
                page_number: p_num,
                kind_label: sh.kind.label().to_string(),
                subject: format!("Shape: {}", sh.kind.label()),
                contents: sh.callout_text.clone().unwrap_or_default(),
                author: sh.author.clone(),
                color_hex: color_to_hex(sh.stroke_color),
                opacity: sh.opacity,
                reply_count: sh.replies.len(),
                numeric_value: shape_metric(sh),
                custom_fields: HashMap::new(),
            });
        }
        for sn in &page.sticky_notes {
            let author = sn
                .comments
                .first()
                .map(|c| c.author.clone())
                .unwrap_or_default();
            rows.push(MarkupRow {
                id: sn.id,
                page_index: p_idx,
                page_number: p_num,
                kind_label: "Sticky Note".to_string(),
                subject: "Sticky Note".to_string(),
                contents: sn.text.clone(),
                author,
                color_hex: color_to_hex(sn.color),
                opacity: 1.0,
                reply_count: sn.comments.len(),
                numeric_value: None,
                custom_fields: HashMap::new(),
            });
        }
        for tb in &page.text_boxes {
            if tb.text.trim().is_empty() {
                continue;
            }
            let author = tb
                .comments
                .first()
                .map(|c| c.author.clone())
                .unwrap_or_default();
            rows.push(MarkupRow {
                id: tb.id,
                page_index: p_idx,
                page_number: p_num,
                kind_label: "Text Box".to_string(),
                subject: "Text Box".to_string(),
                contents: tb.text.clone(),
                author,
                color_hex: color_to_hex(tb.color),
                opacity: 1.0,
                reply_count: tb.comments.len(),
                numeric_value: None,
                custom_fields: HashMap::new(),
            });
        }
        for tp in &page.tape_strips {
            rows.push(MarkupRow {
                id: tp.id,
                page_index: p_idx,
                page_number: p_num,
                kind_label: "Study Tape".to_string(),
                subject: "Study Tape".to_string(),
                contents: if tp.revealed { "Revealed" } else { "Hidden" }.to_string(),
                author: String::new(),
                color_hex: color_to_hex(tp.color),
                opacity: 1.0,
                reply_count: 0,
                numeric_value: None,
                custom_fields: HashMap::new(),
            });
        }
        for m in &page.measurements {
            let (val, cap) = crate::engine::measure::evaluate_measurement(page, m);
            rows.push(MarkupRow {
                id: m.id,
                page_index: p_idx,
                page_number: p_num,
                kind_label: m.kind.label().to_string(),
                subject: format!("Measure: {}", m.kind.label()),
                contents: cap,
                author: m.author.clone(),
                color_hex: color_to_hex(m.color),
                opacity: m.opacity,
                reply_count: m.replies.len(),
                numeric_value: Some(val),
                custom_fields: m.custom_fields.clone(),
            });
        }
    }
    rows
}

pub fn filter_and_sort_rows(rows: &[MarkupRow], q: &MarkupQuery) -> Vec<MarkupRow> {
    use std::fmt::Write;
    let needle = q.search.trim().to_lowercase();
    let mut hay = String::new();
    let push_lower = |out: &mut String, s: &str| {
        if s.is_ascii() {
            out.extend(s.bytes().map(|b| (b as char).to_ascii_lowercase()));
        } else {
            out.push_str(&s.to_lowercase());
        }
    };
    let mut out = Vec::new();
    for r in rows {
        if let Some(kf) = &q.kind_filter
            && !kf.is_empty()
            && !r.kind_label.eq_ignore_ascii_case(kf)
        {
            continue;
        }
        if let Some(af) = &q.author_filter
            && !af.is_empty()
            && !r.author.eq_ignore_ascii_case(af)
        {
            continue;
        }
        if let Some(cf) = &q.color_filter
            && !cf.is_empty()
            && !r.color_hex.eq_ignore_ascii_case(cf)
        {
            continue;
        }
        if !needle.is_empty() {
            hay.clear();
            push_lower(&mut hay, &r.subject);
            hay.push(' ');
            push_lower(&mut hay, &r.contents);
            hay.push(' ');
            push_lower(&mut hay, &r.author);
            hay.push(' ');
            push_lower(&mut hay, &r.kind_label);
            let _ = write!(&mut hay, " p{}", r.page_number);
            if !hay.contains(&needle) {
                continue;
            }
        }
        out.push(r.clone());
    }

    out.sort_by(|a, b| {
        let ord = match q.sort_by {
            MarkupSortField::Page => a.page_index.cmp(&b.page_index),
            MarkupSortField::Kind => a.kind_label.cmp(&b.kind_label),
            MarkupSortField::Author => a.author.cmp(&b.author),
            MarkupSortField::Color => a.color_hex.cmp(&b.color_hex),
            MarkupSortField::Subject => a.subject.cmp(&b.subject),
            MarkupSortField::NumericValue => a
                .numeric_value
                .unwrap_or(0.0)
                .total_cmp(&b.numeric_value.unwrap_or(0.0)),
            MarkupSortField::Replies => a.reply_count.cmp(&b.reply_count),
        };
        if q.descending { ord.reverse() } else { ord }
    });
    out
}

pub fn group_rows(rows: &[MarkupRow], by: MarkupGroupBy) -> Vec<(String, Vec<MarkupRow>)> {
    if by == MarkupGroupBy::None {
        return vec![("All Markups".to_string(), rows.to_vec())];
    }
    let mut map: BTreeMap<String, Vec<MarkupRow>> = BTreeMap::new();
    for r in rows {
        let key = match by {
            MarkupGroupBy::None => "All".to_string(),
            MarkupGroupBy::Page => format!("Page {}", r.page_number),
            MarkupGroupBy::Kind => r.kind_label.clone(),
            MarkupGroupBy::Author => {
                if r.author.is_empty() {
                    "(Unattributed)".to_string()
                } else {
                    r.author.clone()
                }
            }
            MarkupGroupBy::Color => r.color_hex.clone(),
        };
        map.entry(key).or_default().push(r.clone());
    }
    map.into_iter().collect()
}

pub fn compute_aggregations(rows: &[MarkupRow], custom_columns: &[String]) -> MarkupAggregations {
    let mut agg = MarkupAggregations {
        count: rows.len(),
        ..Default::default()
    };
    let mut num_count = 0usize;
    for r in rows {
        agg.reply_total += r.reply_count;
        if let Some(v) = r.numeric_value {
            agg.numeric_sum += v;
            num_count += 1;
        }
        for col in custom_columns {
            if let Some(raw) = r.custom_fields.get(col)
                && let Ok(v) = raw.trim().parse::<f64>()
            {
                if let Some(sum) = agg.custom_numeric_sums.get_mut(col) {
                    *sum += v;
                } else {
                    agg.custom_numeric_sums.insert(col.clone(), v);
                }
            }
        }
    }
    if num_count > 0 {
        agg.numeric_avg = Some(agg.numeric_sum / num_count as f64);
    }
    agg
}

pub fn add_reply_to_annotation(page: &mut Page, target_id: Uuid, author: &str, body: &str) -> bool {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return false;
    }
    let who = if author.trim().is_empty() {
        "Author".to_string()
    } else {
        author.trim().to_string()
    };
    for tm in &mut page.text_markups {
        if tm.id == target_id {
            tm.replies.push(AnnotationReply {
                id: Uuid::new_v4(),
                author: who,
                body: trimmed.to_string(),
                created_at: Utc::now(),
            });
            page.bump_dirty();
            return true;
        }
    }
    for sh in &mut page.shapes {
        if sh.id == target_id {
            sh.replies.push(AnnotationReply {
                id: Uuid::new_v4(),
                author: who,
                body: trimmed.to_string(),
                created_at: Utc::now(),
            });
            page.bump_dirty();
            return true;
        }
    }
    for sn in &mut page.sticky_notes {
        if sn.id == target_id {
            sn.comments.push(CommentEntry {
                id: Uuid::new_v4(),
                author: who,
                body: trimmed.to_string(),
                timestamp: Utc::now().to_rfc3339(),
            });
            page.bump_dirty();
            return true;
        }
    }
    for tb in &mut page.text_boxes {
        if tb.id == target_id {
            tb.comments.push(CommentEntry {
                id: Uuid::new_v4(),
                author: who,
                body: trimmed.to_string(),
                timestamp: Utc::now().to_rfc3339(),
            });
            page.bump_dirty();
            return true;
        }
    }
    for m in &mut page.measurements {
        if m.id == target_id {
            m.replies.push(AnnotationReply {
                id: Uuid::new_v4(),
                author: who,
                body: trimmed.to_string(),
                created_at: Utc::now(),
            });
            page.bump_dirty();
            return true;
        }
    }
    false
}

/// Set or clear the `ReviewStatus` custom field (`Accepted`, `Rejected`, `Cancelled`, `Completed`, or empty).
pub fn set_markup_review_status(
    notebook: &mut Notebook,
    page_idx: usize,
    target_id: Uuid,
    status: &str,
) -> bool {
    let Some(page) = notebook.pages.get_mut(page_idx) else {
        return false;
    };
    let clean = match status.trim().to_ascii_lowercase().as_str() {
        "" | "none" => "",
        "accepted" => "Accepted",
        "rejected" => "Rejected",
        "cancelled" | "canceled" => "Cancelled",
        "completed" => "Completed",
        _ => return false,
    };
    for tm in &mut page.text_markups {
        if tm.id == target_id {
            if clean.is_empty() {
                tm.custom_fields.remove("ReviewStatus");
            } else {
                tm.custom_fields
                    .insert("ReviewStatus".to_string(), clean.to_string());
            }
            page.bump_dirty();
            return true;
        }
    }
    false
}

/// Update the comment body (`note` / `text`) of a highlight markup or sticky note.
pub fn update_markup_note(
    notebook: &mut Notebook,
    page_idx: usize,
    target_id: Uuid,
    note: String,
) -> bool {
    let Some(page) = notebook.pages.get_mut(page_idx) else {
        return false;
    };
    for tm in &mut page.text_markups {
        if tm.id == target_id {
            tm.note = note.trim().to_string();
            page.bump_dirty();
            return true;
        }
    }
    for sn in &mut page.sticky_notes {
        if sn.id == target_id {
            sn.text = note.trim().to_string();
            page.bump_dirty();
            return true;
        }
    }
    false
}

/// Export a printable Tagged PDF comment summary grouped by page, with status, notes, and replies.
pub fn export_comment_summary_pdf(notebook: &Notebook, title: &str) -> Result<Vec<u8>, String> {
    use crate::engine::pagesetup::PageSetup;
    use crate::engine::richtext::FlowMeta;
    use crate::engine::wordcraft::{
        DocBlock, ParaProps, WordDocumentData, export_text_document_pdf,
    };
    use crate::model::archive::NotebookAssets;

    let heading_props = |level: u8| ParaProps {
        heading_level: level,
        ..Default::default()
    };
    let doc_title = if title.trim().is_empty() {
        "Comment summary"
    } else {
        title.trim()
    };
    let mut blocks: Vec<DocBlock> = vec![DocBlock::Paragraph {
        id: 1,
        text: format!("{doc_title} — Comment summary"),
        runs: Vec::new(),
        props: heading_props(1),
    }];
    let mut next_id = 2u32;
    let mut any = false;
    for (p_idx, page) in notebook.pages.iter().enumerate() {
        let has_any = !page.text_markups.is_empty()
            || !page.sticky_notes.is_empty()
            || !page.pdf_text_overrides.is_empty()
            || !page.measurements.is_empty();
        if !has_any {
            continue;
        }
        any = true;
        blocks.push(DocBlock::Paragraph {
            id: next_id,
            text: format!("Page {}", p_idx + 1),
            runs: Vec::new(),
            props: heading_props(2),
        });
        next_id += 1;

        for tm in &page.text_markups {
            let status = tm
                .custom_fields
                .get("ReviewStatus")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| format!(" [{s}]"))
                .unwrap_or_default();
            let author = if tm.author.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", tm.author.trim())
            };
            let ts = tm.created_at.format("%Y-%m-%d %H:%M UTC");
            let mut body = format!("{}{status}{author} · {ts}", tm.kind.label());
            if !tm.text_excerpt.trim().is_empty() {
                body.push_str(": “");
                body.push_str(tm.text_excerpt.trim());
                body.push('”');
            }
            if !tm.note.trim().is_empty() {
                body.push_str(" — ");
                body.push_str(tm.note.trim());
            }
            blocks.push(DocBlock::Paragraph {
                id: next_id,
                text: body,
                runs: Vec::new(),
                props: ParaProps::default(),
            });
            next_id += 1;
            for r in &tm.replies {
                let rts = r.created_at.format("%Y-%m-%d %H:%M UTC");
                blocks.push(DocBlock::Paragraph {
                    id: next_id,
                    text: format!("• {} ({rts}): {}", r.author.trim(), r.body.trim()),
                    runs: Vec::new(),
                    props: ParaProps {
                        indent_left_mm: 8.0,
                        ..Default::default()
                    },
                });
                next_id += 1;
            }
        }
        for sn in &page.sticky_notes {
            let head = if sn.title.trim().is_empty() {
                "Sticky Note".to_string()
            } else {
                format!("Sticky Note — {}", sn.title.trim())
            };
            blocks.push(DocBlock::Paragraph {
                id: next_id,
                text: format!("{head}: {}", sn.text.trim()),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
            next_id += 1;
            for c in &sn.comments {
                blocks.push(DocBlock::Paragraph {
                    id: next_id,
                    text: format!("• {}: {}", c.author.trim(), c.body.trim()),
                    runs: Vec::new(),
                    props: ParaProps {
                        indent_left_mm: 8.0,
                        ..Default::default()
                    },
                });
                next_id += 1;
            }
        }
        for ov in &page.pdf_text_overrides {
            blocks.push(DocBlock::Paragraph {
                id: next_id,
                text: format!("Text edit: {}", ov.replacement_text.trim()),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
            next_id += 1;
        }
        for m in &page.measurements {
            let (_, cap) = crate::engine::measure::evaluate_measurement(page, m);
            blocks.push(DocBlock::Paragraph {
                id: next_id,
                text: format!("Measure ({}): {cap}", m.kind.label()),
                runs: Vec::new(),
                props: ParaProps::default(),
            });
            next_id += 1;
        }
    }
    if !any {
        blocks.push(DocBlock::Paragraph {
            id: next_id,
            text: "No comments or markups in this document.".to_string(),
            runs: Vec::new(),
            props: ParaProps::default(),
        });
    }
    let word_data = WordDocumentData {
        blocks,
        ..Default::default()
    };
    let bytes = export_text_document_pdf(
        &format!("{doc_title} — Comment summary"),
        "",
        &FlowMeta::default(),
        &PageSetup::default(),
        &word_data,
        &NotebookAssets::default(),
    );
    if bytes.is_empty() {
        Err("Failed to create comment summary PDF".to_string())
    } else {
        Ok(bytes)
    }
}

/// Apply an annotation found on `source_page_idx` to all valid indices in `target_pages`.
pub fn apply_annotation_to_pages(
    notebook: &mut Notebook,
    source_page_idx: usize,
    annotation_id: Uuid,
    target_pages: &[usize],
) -> usize {
    let Some(src) = notebook.pages.get(source_page_idx).cloned() else {
        return 0;
    };
    let mut applied = 0usize;
    let total_pages = notebook.pages.len();
    for &p_idx in target_pages {
        if p_idx == source_page_idx || p_idx >= total_pages {
            continue;
        }
        let dst = &mut notebook.pages[p_idx];
        if let Some(sh) = src.shapes.iter().find(|s| s.id == annotation_id) {
            let mut c = sh.clone();
            c.id = Uuid::new_v4();
            for reply in &mut c.replies {
                reply.id = Uuid::new_v4();
            }
            dst.shapes.push(c);
            dst.bump_dirty();
            applied += 1;
        } else if let Some(tb) = src.text_boxes.iter().find(|t| t.id == annotation_id) {
            let mut c = tb.clone();
            c.id = Uuid::new_v4();
            for reply in &mut c.comments {
                reply.id = Uuid::new_v4();
            }
            dst.text_boxes.push(c);
            dst.bump_dirty();
            applied += 1;
        } else if let Some(sn) = src.sticky_notes.iter().find(|s| s.id == annotation_id) {
            let mut c = sn.clone();
            c.id = Uuid::new_v4();
            for reply in &mut c.comments {
                reply.id = Uuid::new_v4();
            }
            dst.sticky_notes.push(c);
            dst.bump_dirty();
            applied += 1;
        } else if let Some(tm) = src.text_markups.iter().find(|t| t.id == annotation_id) {
            let mut c = tm.clone();
            c.id = Uuid::new_v4();
            for reply in &mut c.replies {
                reply.id = Uuid::new_v4();
            }
            dst.text_markups.push(c);
            dst.bump_dirty();
            applied += 1;
        } else if let Some(img) = src.images.iter().find(|i| i.id == annotation_id) {
            let mut c = img.clone();
            c.id = Uuid::new_v4();
            dst.images.push(c);
            dst.bump_dirty();
            applied += 1;
        } else if let Some(m) = src.measurements.iter().find(|x| x.id == annotation_id) {
            let mut c = m.clone();
            c.id = Uuid::new_v4();
            for reply in &mut c.replies {
                reply.id = Uuid::new_v4();
            }
            dst.measurements.push(c);
            dst.bump_dirty();
            applied += 1;
        }
    }
    applied
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn export_markups_csv(rows: &[MarkupRow], custom_columns: &[String]) -> String {
    let mut out = String::new();
    out.push_str("ID,Page,Kind,Subject,Contents,Author,Color,Opacity,Replies,NumericValue");
    for col in custom_columns {
        let _ = write!(out, ",{}", csv_escape(col));
    }
    out.push('\n');
    for r in rows {
        let num = r
            .numeric_value
            .map(|v| format!("{v:.3}"))
            .unwrap_or_default();
        let _ = write!(
            out,
            "{},{},{},{},{},{},{},{:.2},{},{}",
            r.id,
            r.page_number,
            csv_escape(&r.kind_label),
            csv_escape(&r.subject),
            csv_escape(&r.contents),
            csv_escape(&r.author),
            r.color_hex,
            r.opacity,
            r.reply_count,
            num
        );
        for col in custom_columns {
            let v = r.custom_fields.get(col).map(|s| s.as_str()).unwrap_or("");
            let _ = write!(out, ",{}", csv_escape(v));
        }
        out.push('\n');
    }
    out
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut in_quotes = false;
    while i < chars.len() {
        let c = chars[i];
        if in_quotes {
            if c == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    cur.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            cols.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
        i += 1;
    }
    cols.push(cur);
    cols
}

pub fn import_markups_csv(notebook: &mut Notebook, csv_text: &str) -> Result<usize, String> {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Err("CSV is empty".to_string());
    };
    let headers: Vec<String> = parse_csv_line(header_line)
        .into_iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    let idx = |name: &str| headers.iter().position(|h| h == name);
    let page_col = idx("page").unwrap_or(1);
    let kind_col = idx("kind").unwrap_or(2);
    let contents_col = idx("contents").unwrap_or(4);
    let author_col = idx("author").unwrap_or(5);
    let color_col = idx("color").unwrap_or(6);

    let mut imported = 0usize;
    for line in lines {
        let cols = parse_csv_line(line);
        if cols.len() <= 2 {
            continue;
        }
        let page_num = cols
            .get(page_col)
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(1);
        let p_idx = page_num
            .saturating_sub(1)
            .min(notebook.pages.len().saturating_sub(1));
        let kind = cols
            .get(kind_col)
            .map(|s| s.trim())
            .unwrap_or("Sticky Note");
        let contents = cols.get(contents_col).cloned().unwrap_or_default();
        let author = cols.get(author_col).cloned().unwrap_or_default();
        let color = cols
            .get(color_col)
            .and_then(|s| RgbaColor::from_hex(s.trim()))
            .unwrap_or(RgbaColor::rgb(255, 235, 120));

        let page = &mut notebook.pages[p_idx];
        if kind.eq_ignore_ascii_case("Text Box") {
            page.text_boxes.push(TextBox {
                x: 20.0,
                y: 20.0 + (imported % 8) as f32 * 18.0,
                text: contents,
                color,
                comments: if author.is_empty() {
                    Vec::new()
                } else {
                    vec![CommentEntry {
                        id: Uuid::new_v4(),
                        author,
                        body: "Imported".to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                    }]
                },
                ..Default::default()
            });
        } else {
            page.sticky_notes.push(StickyNote {
                x: 20.0,
                y: 20.0 + (imported % 8) as f32 * 22.0,
                color,
                text: contents,
                comments: if author.is_empty() {
                    Vec::new()
                } else {
                    vec![CommentEntry {
                        id: Uuid::new_v4(),
                        author,
                        body: "Imported".to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                    }]
                },
                ..Default::default()
            });
        }
        page.bump_dirty();
        imported += 1;
    }
    Ok(imported)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn rect_to_pdf_attr(page_h_mm: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> String {
    let lx = x0.min(x1) * MM_TO_PT;
    let rx = x0.max(x1) * MM_TO_PT;
    let by = (page_h_mm - y0.max(y1)) * MM_TO_PT;
    let ty = (page_h_mm - y0.min(y1)) * MM_TO_PT;
    format!("{lx:.2},{by:.2},{rx:.2},{ty:.2}")
}

fn xfdf_reply(
    xml: &mut String,
    page: usize,
    rect: &str,
    ids: (Uuid, Uuid),
    author: &str,
    body: &str,
    date: &str,
) {
    let (parent, id) = ids;
    let _ = writeln!(
        xml,
        "    <text page=\"{page}\" rect=\"{rect}\" name=\"{id}\" inreplyto=\"{parent}\" title=\"{}\" date=\"{}\"><contents>{}</contents></text>",
        xml_escape(author),
        xml_escape(date),
        xml_escape(body)
    );
}

fn xfdf_annotation_replies(
    xml: &mut String,
    page: usize,
    rect: &str,
    parent: Uuid,
    replies: &[AnnotationReply],
) {
    for r in replies {
        xfdf_reply(
            xml,
            page,
            rect,
            (parent, r.id),
            &r.author,
            &r.body,
            &r.created_at.to_rfc3339(),
        );
    }
}

fn xfdf_note_replies(
    xml: &mut String,
    page: usize,
    rect: &str,
    parent: Uuid,
    replies: &[CommentEntry],
) {
    for r in replies {
        xfdf_reply(
            xml,
            page,
            rect,
            (parent, r.id),
            &r.author,
            &r.body,
            &r.timestamp,
        );
    }
}

pub fn export_notebook_xfdf(notebook: &Notebook, source_pdf_name: &str) -> String {
    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n");
    let _ = writeln!(xml, "  <f href=\"{}\"/>", xml_escape(source_pdf_name));
    xml.push_str("  <annots>\n");
    for (p_idx, page) in notebook.pages.iter().enumerate() {
        let ph = page.height_mm;
        for tm in &page.text_markups {
            let tag = match tm.kind {
                TextMarkupKind::Highlight => "highlight",
                TextMarkupKind::Underline => "underline",
                TextMarkupKind::Strikeout => "strikeout",
                TextMarkupKind::Squiggly => "squiggly",
            };
            let a = tm.aabb();
            let rect = rect_to_pdf_attr(ph, a.min_x, a.min_y, a.max_x, a.max_y);
            let mut coords = Vec::new();
            for &[x0, y0, x1, y1] in &tm.quads_mm {
                let lx = x0.min(x1) * MM_TO_PT;
                let rx = x0.max(x1) * MM_TO_PT;
                let ty = (ph - y0.min(y1)) * MM_TO_PT;
                let by = (ph - y0.max(y1)) * MM_TO_PT;
                coords.push(format!(
                    "{lx:.2},{ty:.2},{rx:.2},{ty:.2},{lx:.2},{by:.2},{rx:.2},{by:.2}"
                ));
            }
            let date = tm.created_at.to_rfc3339();
            let status = tm
                .custom_fields
                .get("ReviewStatus")
                .filter(|s| {
                    matches!(
                        s.as_str(),
                        "Accepted" | "Rejected" | "Cancelled" | "Completed" | "None"
                    )
                })
                .map(|s| format!(" state=\"{}\" statemodel=\"Review\"", xml_escape(s)))
                .unwrap_or_default();
            let _ = writeln!(
                xml,
                "    <{tag} page=\"{p_idx}\" rect=\"{rect}\" coords=\"{}\" color=\"{}\" opacity=\"{:.2}\" name=\"{}\" title=\"{}\" date=\"{date}\"{status}>",
                coords.join(","),
                color_to_hex(tm.color),
                tm.opacity,
                tm.id,
                xml_escape(&tm.author)
            );
            let body = if tm.note.is_empty() {
                &tm.text_excerpt
            } else {
                &tm.note
            };
            let _ = writeln!(xml, "      <contents>{}</contents>", xml_escape(body));
            let _ = writeln!(xml, "    </{tag}>");
            xfdf_annotation_replies(&mut xml, p_idx, &rect, tm.id, &tm.replies);
        }
        for sh in &page.shapes {
            let a = sh.aabb();
            let rect = rect_to_pdf_attr(ph, a.min_x, a.min_y, a.max_x, a.max_y);
            let color = color_to_hex(sh.stroke_color);
            match sh.kind {
                ShapeKind::Rectangle | ShapeKind::CloudedRectangle => {
                    let _ = writeln!(
                        xml,
                        "    <square page=\"{p_idx}\" rect=\"{rect}\" color=\"{color}\" opacity=\"{:.2}\" width=\"{:.2}\" name=\"{}\" title=\"{}\"/>",
                        sh.opacity,
                        sh.stroke_width_mm * MM_TO_PT,
                        sh.id,
                        xml_escape(&sh.author)
                    );
                }
                ShapeKind::Ellipse | ShapeKind::Circle => {
                    let _ = writeln!(
                        xml,
                        "    <circle page=\"{p_idx}\" rect=\"{rect}\" color=\"{color}\" opacity=\"{:.2}\" width=\"{:.2}\" name=\"{}\"/>",
                        sh.opacity,
                        sh.stroke_width_mm * MM_TO_PT,
                        sh.id
                    );
                }
                ShapeKind::Line | ShapeKind::Arrow if sh.points.len() >= 2 => {
                    let (x0, y0) = sh.points[0];
                    let (x1, y1) = sh.points[1];
                    let _ = writeln!(
                        xml,
                        "    <line page=\"{p_idx}\" rect=\"{rect}\" start=\"{:.2},{:.2}\" end=\"{:.2},{:.2}\" color=\"{color}\" opacity=\"{:.2}\" width=\"{:.2}\" name=\"{}\"/>",
                        x0 * MM_TO_PT,
                        (ph - y0) * MM_TO_PT,
                        x1 * MM_TO_PT,
                        (ph - y1) * MM_TO_PT,
                        sh.opacity,
                        sh.stroke_width_mm * MM_TO_PT,
                        sh.id
                    );
                }
                ShapeKind::CalloutBox | ShapeKind::SpeechBubble => {
                    let _ = writeln!(
                        xml,
                        "    <freetext page=\"{p_idx}\" rect=\"{rect}\" color=\"{color}\" name=\"{}\"><contents>{}</contents></freetext>",
                        sh.id,
                        xml_escape(sh.callout_text.as_deref().unwrap_or(""))
                    );
                }
                ShapeKind::Polyline | ShapeKind::Polygon | ShapeKind::Triangle => {
                    let tag = if sh.kind == ShapeKind::Polyline {
                        "polyline"
                    } else {
                        "polygon"
                    };
                    let verts: Vec<String> = sh
                        .points
                        .iter()
                        .map(|&(x, y)| format!("{:.2},{:.2}", x * MM_TO_PT, (ph - y) * MM_TO_PT))
                        .collect();
                    let _ = writeln!(
                        xml,
                        "    <{tag} page=\"{p_idx}\" rect=\"{rect}\" color=\"{color}\" opacity=\"{:.2}\" name=\"{}\"><vertices>{}</vertices></{tag}>",
                        sh.opacity,
                        sh.id,
                        verts.join(";")
                    );
                }
                _ => continue,
            }
            xfdf_annotation_replies(&mut xml, p_idx, &rect, sh.id, &sh.replies);
        }
        for sn in &page.sticky_notes {
            let rect = rect_to_pdf_attr(ph, sn.x, sn.y, sn.x + 8.0, sn.y + 8.0);
            let _ = writeln!(
                xml,
                "    <text page=\"{p_idx}\" rect=\"{rect}\" color=\"{}\" name=\"{}\" subject=\"{}\"><contents>{}</contents></text>",
                color_to_hex(sn.color),
                sn.id,
                xml_escape(&sn.title),
                xml_escape(&sn.text)
            );
            xfdf_note_replies(&mut xml, p_idx, &rect, sn.id, &sn.comments);
        }
        for tb in &page.text_boxes {
            let rect = rect_to_pdf_attr(ph, tb.x, tb.y, tb.x + tb.width, tb.y + tb.height);
            let _ = writeln!(
                xml,
                "    <freetext page=\"{p_idx}\" rect=\"{rect}\" color=\"{}\" name=\"{}\"><contents>{}</contents></freetext>",
                color_to_hex(tb.color),
                tb.id,
                xml_escape(&tb.text)
            );
            xfdf_note_replies(&mut xml, p_idx, &rect, tb.id, &tb.comments);
        }
    }
    xml.push_str("  </annots>\n</xfdf>\n");
    xml
}

fn pdf_numbers(s: &str) -> Result<Vec<f32>, String> {
    let numbers: Result<Vec<_>, _> = s
        .split([',', ';'])
        .map(|v| v.trim().parse::<f32>())
        .collect();
    let numbers = numbers.map_err(|_| "XFDF contains an invalid coordinate".to_string())?;
    if numbers.is_empty()
        || numbers.len() > 80_000
        || numbers
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 1_000_000.)
    {
        return Err("XFDF coordinates exceed safety limits".into());
    }
    Ok(numbers)
}

fn points_rect(page_h_mm: f32, nums: &[f32]) -> [f32; 4] {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for pair in nums.as_chunks::<2>().0 {
        let (x, y) = (pair[0] * PT_TO_MM, page_h_mm - pair[1] * PT_TO_MM);
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x),
            bounds[3].max(y),
        ];
    }
    bounds
}

fn parse_rect_mm(page_h_mm: f32, s: &str) -> Result<[f32; 4], String> {
    let nums = pdf_numbers(s)?;
    if nums.len() != 4 {
        return Err("XFDF rectangle needs four coordinates".into());
    }
    Ok(points_rect(page_h_mm, &nums))
}

fn node_date(node: roxmltree::Node<'_, '_>) -> chrono::DateTime<Utc> {
    node.attribute("date")
        .and_then(|s| {
            chrono::DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|d| d.with_timezone(&Utc))
                .or_else(|| {
                    chrono::NaiveDateTime::parse_from_str(s, "D:%Y%m%d%H%M%SZ")
                        .ok()
                        .map(|d| d.and_utc())
                })
                .or_else(|| {
                    chrono::DateTime::parse_from_str(&s.replace('\'', ""), "D:%Y%m%d%H%M%S%z")
                        .ok()
                        .map(|d| d.with_timezone(&Utc))
                })
        })
        .unwrap_or_else(Utc::now)
}

fn xfdf_body(node: roxmltree::Node<'_, '_>) -> String {
    node.children()
        .find(|c| c.has_tag_name("contents"))
        .map(|c| {
            c.descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect::<String>()
        })
        .unwrap_or_default()
}

pub fn import_xfdf_into_notebook(notebook: &mut Notebook, xml_str: &str) -> Result<usize, String> {
    if xml_str.len() > 16 * 1024 * 1024 {
        return Err("XFDF exceeds the 16 MiB safety limit".into());
    }
    let doc = crate::model::import_safety::parse_xml(xml_str)
        .map_err(|e| format!("XFDF parse error: {e}"))?;
    let Some(annots) = doc.descendants().find(|n| n.has_tag_name("annots")) else {
        return Ok(0);
    };
    // Only affected pages are cloned. Nothing is committed until every supported record
    // and thread reference is valid. Invalid page numbers must never be clamped.
    let mut staged = BTreeMap::<usize, Page>::new();
    let mut names = HashMap::<(usize, &str), Uuid>::new();
    let mut replies = Vec::new();
    let mut count = 0;
    for (index, node) in annots.children().filter(|n| n.is_element()).enumerate() {
        if index >= 20_000 {
            return Err("XFDF exceeds the 20,000-annotation safety limit".into());
        }
        let tag = node.tag_name().name();
        if !matches!(
            tag,
            "highlight"
                | "underline"
                | "strikeout"
                | "squiggly"
                | "text"
                | "freetext"
                | "square"
                | "circle"
                | "line"
                | "polyline"
                | "polygon"
        ) {
            continue;
        }
        let p_idx = node
            .attribute("page")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&p| p < notebook.pages.len())
            .ok_or("XFDF annotation has an invalid page number")?;
        let ph = notebook.pages[p_idx].height_mm;
        if !ph.is_finite() || ph <= 0. {
            return Err("XFDF destination page has invalid dimensions".into());
        }
        let id = node
            .attribute("name")
            .and_then(|s| Uuid::parse_str(s).ok())
            .unwrap_or_else(Uuid::new_v4);
        if let Some(name) = node.attribute("name")
            && names.insert((p_idx, name), id).is_some()
        {
            return Err("XFDF contains duplicate annotation names on one page".into());
        }
        if let Some(parent) = node.attribute("inreplyto") {
            replies.push((p_idx, parent, id, node));
            continue;
        }
        let rect = parse_rect_mm(
            ph,
            node.attribute("rect")
                .ok_or("XFDF annotation is missing its rectangle")?,
        )?;
        let color = node
            .attribute("color")
            .and_then(RgbaColor::from_hex)
            .unwrap_or(RgbaColor::rgb(255, 220, 40));
        let opacity = node
            .attribute("opacity")
            .map(|s| s.parse::<f32>())
            .transpose()
            .map_err(|_| "XFDF contains invalid opacity")?
            .unwrap_or(1.);
        if !opacity.is_finite() || !(0. ..=1.).contains(&opacity) {
            return Err("XFDF contains invalid opacity".into());
        }
        let author = node.attribute("title").unwrap_or("").to_string();
        let contents = xfdf_body(node);
        let page = staged
            .entry(p_idx)
            .or_insert_with(|| notebook.pages[p_idx].clone());
        if page.text_markups.iter().any(|m| m.id == id)
            || page.shapes.iter().any(|m| m.id == id)
            || page.text_boxes.iter().any(|m| m.id == id)
            || page.sticky_notes.iter().any(|m| m.id == id)
        {
            return Err("XFDF annotation already exists on the destination page".into());
        }
        match tag {
            "highlight" | "underline" | "strikeout" | "squiggly" => {
                let kind = match tag {
                    "underline" => TextMarkupKind::Underline,
                    "strikeout" => TextMarkupKind::Strikeout,
                    "squiggly" => TextMarkupKind::Squiggly,
                    _ => TextMarkupKind::Highlight,
                };
                let quads_mm = if let Some(coords) = node.attribute("coords") {
                    let nums = pdf_numbers(coords)?;
                    if !nums.len().is_multiple_of(8) {
                        return Err(
                            "XFDF highlight has incomplete quadrilateral coordinates".into()
                        );
                    }
                    nums.as_chunks::<8>()
                        .0
                        .iter()
                        .map(|q| points_rect(ph, q))
                        .collect()
                } else {
                    vec![rect]
                };
                if quads_mm.iter().any(|q| q[0] >= q[2] || q[1] >= q[3]) {
                    return Err("XFDF contains an empty highlight rectangle".into());
                }
                let mut custom_fields = HashMap::new();
                if node.attribute("statemodel") == Some("Review")
                    && let Some(status) = node.attribute("state")
                {
                    custom_fields.insert("ReviewStatus".into(), status.into());
                }
                page.text_markups.push(TextMarkup {
                    id,
                    kind,
                    quads_mm,
                    color,
                    opacity,
                    text_excerpt: String::new(),
                    note: contents,
                    author,
                    created_at: node_date(node),
                    replies: Vec::new(),
                    layer_id: None,
                    custom_fields,
                });
            }
            "text" => page.sticky_notes.push(StickyNote {
                id,
                x: rect[0],
                y: rect[1],
                color,
                text: contents,
                title: node.attribute("subject").unwrap_or("").to_owned(),
                ..Default::default()
            }),
            "freetext" => page.text_boxes.push(TextBox {
                id,
                x: rect[0],
                y: rect[1],
                width: (rect[2] - rect[0]).max(1.),
                height: (rect[3] - rect[1]).max(1.),
                text: contents,
                color,
                ..Default::default()
            }),
            _ => {
                let kind = match tag {
                    "circle" => ShapeKind::Ellipse,
                    "line" => ShapeKind::Line,
                    "polyline" => ShapeKind::Polyline,
                    "polygon" => ShapeKind::Polygon,
                    _ => ShapeKind::Rectangle,
                };
                let point = |x: f32, y: f32| (x * PT_TO_MM, ph - y * PT_TO_MM);
                let points = match tag {
                    "line"
                        if node.attribute("start").is_some() && node.attribute("end").is_some() =>
                    {
                        let a = pdf_numbers(node.attribute("start").unwrap())?;
                        let b = pdf_numbers(node.attribute("end").unwrap())?;
                        if a.len() != 2 || b.len() != 2 {
                            return Err("XFDF line endpoints are invalid".into());
                        }
                        vec![point(a[0], a[1]), point(b[0], b[1])]
                    }
                    "polyline" | "polygon" => {
                        let verts = node
                            .children()
                            .find(|n| n.has_tag_name("vertices"))
                            .and_then(|n| n.text())
                            .ok_or("XFDF shape is missing its vertices")?;
                        let nums = pdf_numbers(verts)?;
                        if !nums.len().is_multiple_of(2)
                            || nums.len() < if tag == "polygon" { 6 } else { 4 }
                        {
                            return Err("XFDF shape has invalid vertices".into());
                        }
                        nums.as_chunks::<2>()
                            .0
                            .iter()
                            .map(|p| point(p[0], p[1]))
                            .collect()
                    }
                    _ => vec![(rect[0], rect[1]), (rect[2], rect[3])],
                };
                let width = node
                    .attribute("width")
                    .map(|s| s.parse::<f32>())
                    .transpose()
                    .map_err(|_| "XFDF has invalid stroke width")?
                    .unwrap_or(2.)
                    * PT_TO_MM;
                if !(0. ..=1000.).contains(&width) {
                    return Err("XFDF has invalid stroke width".into());
                }
                page.shapes.push(VectorShape {
                    id,
                    kind,
                    points,
                    stroke_color: color,
                    opacity,
                    stroke_width_mm: width,
                    author,
                    ..Default::default()
                });
            }
        }
        count += 1;
    }
    // Resolve names to parent records, allowing replies to be listed before their parents.
    // The current notebook model has flat threads, so nested replies retain content but
    // are attached to the root annotation rather than preserving tree nesting.
    let parent_of: HashMap<_, _> = replies
        .iter()
        .map(|(page, parent, id, _)| ((*page, *id), *parent))
        .collect();
    for (p_idx, name, id, node) in replies {
        let mut parent = *names
            .get(&(p_idx, name))
            .ok_or("XFDF reply has no parent on the same page")?;
        let mut visited = std::collections::HashSet::new();
        while let Some(name) = parent_of.get(&(p_idx, parent)) {
            if visited.len() >= 64 {
                return Err("XFDF reply nesting exceeds safety limit".into());
            }
            if !visited.insert(parent) {
                return Err("XFDF contains a cyclic reply thread".into());
            }
            parent = *names
                .get(&(p_idx, *name))
                .ok_or("XFDF reply has no parent on the same page")?;
        }
        let page = staged
            .entry(p_idx)
            .or_insert_with(|| notebook.pages[p_idx].clone());
        let author = node.attribute("title").unwrap_or("").to_owned();
        let date = node_date(node);
        let body = xfdf_body(node);
        let reply = AnnotationReply {
            id,
            author: author.clone(),
            body: body.clone(),
            created_at: date,
        };
        let comment = CommentEntry {
            id,
            author,
            body,
            timestamp: date.to_rfc3339(),
        };
        if let Some(m) = page.text_markups.iter_mut().find(|m| m.id == parent) {
            if node.attribute("statemodel") == Some("Review")
                && let Some(status) = node.attribute("state")
            {
                m.custom_fields.insert("ReviewStatus".into(), status.into());
            }
            m.replies.push(reply);
        } else if let Some(m) = page.shapes.iter_mut().find(|m| m.id == parent) {
            m.replies.push(reply);
        } else if let Some(m) = page.sticky_notes.iter_mut().find(|m| m.id == parent) {
            m.comments.push(comment);
        } else if let Some(m) = page.text_boxes.iter_mut().find(|m| m.id == parent) {
            m.comments.push(comment);
        } else {
            return Err("XFDF reply has no supported parent annotation".into());
        }
    }
    for (index, mut page) in staged {
        page.bump_dirty();
        notebook.pages[index] = page;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn markup_aggregation_replies_csv_and_xfdf_round_trip() {
        let mut nb = Notebook::new(
            "MarkupTest",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));

        let mut custom = HashMap::new();
        custom.insert("Cost".to_string(), "12.5".to_string());
        let tm_id = Uuid::new_v4();
        nb.pages[0].text_markups.push(TextMarkup {
            id: tm_id,
            kind: TextMarkupKind::Squiggly,
            quads_mm: vec![[20.0, 30.0, 80.0, 36.0]],
            color: RgbaColor::rgb(220, 40, 40),
            opacity: 0.9,
            text_excerpt: "check section".to_string(),
            note: "needs review".to_string(),
            author: "Ada".to_string(),
            created_at: Utc::now(),
            replies: Vec::new(),
            layer_id: None,
            custom_fields: custom,
        });
        nb.pages[0].shapes.push(VectorShape::simple(
            ShapeKind::Rectangle,
            vec![(10.0, 10.0), (20.0, 15.0)],
            RgbaColor::rgb(0, 120, 220),
            None,
            0.8,
        ));

        assert!(add_reply_to_annotation(
            &mut nb.pages[0],
            tm_id,
            "Bob",
            "Fixed"
        ));
        assert_eq!(apply_annotation_to_pages(&mut nb, 0, tm_id, &[1]), 1);
        assert_eq!(nb.pages[1].text_markups.len(), 1);

        let rows = collect_markup_rows(&nb);
        assert_eq!(rows.len(), 3);
        let agg = compute_aggregations(&rows, &["Cost".to_string()]);
        assert_eq!(agg.reply_total, 2); // duplicated onto page 2
        assert!((agg.custom_numeric_sums["Cost"] - 25.0).abs() < 1e-6);

        let csv = export_markups_csv(&rows, &["Cost".to_string()]);
        assert!(csv.contains("Squiggly") && csv.contains("Cost"));
        let mut nb_csv = Notebook::new(
            "CsvDst",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        assert_eq!(import_markups_csv(&mut nb_csv, &csv).unwrap(), 3);

        let xfdf = export_notebook_xfdf(&nb, "sample.pdf");
        assert!(xfdf.contains("<squiggly") && xfdf.contains("<square"));
        let mut nb_xfdf = Notebook::new(
            "XfdfDst",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb_xfdf.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));
        assert_eq!(import_xfdf_into_notebook(&mut nb_xfdf, &xfdf).unwrap(), 3);
        assert!(!nb_xfdf.pages[0].text_markups.is_empty());
        assert!(!nb_xfdf.pages[0].shapes.is_empty());
        assert_eq!(
            nb_xfdf.pages[0].text_markups[0].replies,
            nb.pages[0].text_markups[0].replies
        );
        assert_eq!(
            nb_xfdf.pages[1].text_markups[0].replies,
            nb.pages[1].text_markups[0].replies
        );
        assert_eq!(nb_xfdf.pages[0].text_markups[0].id, tm_id);
    }

    #[test]
    fn xfdf_multiline_thread_and_status_round_trip() {
        let mut nb = Notebook::new(
            "Review",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let xml = r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
            <text page="0" name="reply-two" inreplyto="reply-one" title="علي" date="2026-12-01T12:30:00Z"><contents>第二 &amp; third</contents></text>
            <highlight page="0" name="external-id" rect="20,600,100,650" coords="20,650,100,650,20,640,100,640,20,620,80,620,20,610,80,610" title="Éva" state="Accepted" statemodel="Review" date="D:20261201120000Z"><contents>check &lt;this&gt;</contents></highlight>
            <text page="0" name="reply-one" inreplyto="external-id" title="山田" date="2026-12-01T12:15:00Z"><contents>First</contents></text>
        </annots></xfdf>"#;
        assert_eq!(import_xfdf_into_notebook(&mut nb, xml).unwrap(), 1);
        let mark = &nb.pages[0].text_markups[0];
        assert_eq!(mark.quads_mm.len(), 2);
        assert_eq!(mark.author, "Éva");
        assert_eq!(mark.note, "check <this>");
        assert_eq!(mark.custom_fields["ReviewStatus"], "Accepted");
        assert_eq!(mark.created_at.to_rfc3339(), "2026-12-01T12:00:00+00:00");
        assert_eq!(mark.replies.len(), 2);
        let exported = export_notebook_xfdf(&nb, "sample.pdf");
        let mut dst = Notebook::new(
            "Destination",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        assert_eq!(import_xfdf_into_notebook(&mut dst, &exported).unwrap(), 1);
        let back = &dst.pages[0].text_markups[0];
        assert_eq!(back.id, mark.id);
        assert_eq!(back.replies, mark.replies);
        assert_eq!(back.custom_fields, mark.custom_fields);
        for (a, b) in back.quads_mm.iter().zip(&mark.quads_mm) {
            assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01));
        }
    }

    #[test]
    fn invalid_xfdf_never_changes_existing_pages() {
        let mut nb = Notebook::new(
            "Review",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let before = serde_json::to_vec(&nb.pages).unwrap();
        for invalid in [
            r#"<text page="99" rect="20,600,40,650"/>"#,
            r#"<text page="0" rect="0,NaN,40,650"/>"#,
            r#"<text page="0" rect="0,nope,20,40,50"/>"#,
            r#"<highlight page="0" rect="0,0,20,40" coords="0,0,20,40"/>"#,
            r#"<text page="0" name="missing-parent" inreplyto="ghost"/>"#,
            r#"<text page="0" name="a" inreplyto="b"/><text page="0" name="b" inreplyto="a"/>"#,
        ] {
            let xml = format!(
                r#"<xfdf><annots><text page="0" rect="0,0,20,40"/>{invalid}</annots></xfdf>"#
            );
            assert!(
                import_xfdf_into_notebook(&mut nb, &xml).is_err(),
                "{invalid}"
            );
            assert_eq!(serde_json::to_vec(&nb.pages).unwrap(), before);
        }
        nb.pages.clear();
        let xml = r#"<xfdf><annots><text page="0" rect="0,0,20,40"/></annots></xfdf>"#;
        assert!(import_xfdf_into_notebook(&mut nb, xml).is_err());
    }

    #[test]
    fn review_status_note_edit_and_summary_pdf_work() {
        let mut nb = Notebook::new(
            "NotesReview",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let tm_id = Uuid::new_v4();
        nb.pages[0].text_markups.push(TextMarkup {
            id: tm_id,
            kind: TextMarkupKind::Highlight,
            quads_mm: vec![[10.0, 20.0, 60.0, 26.0]],
            color: RgbaColor::rgb(255, 235, 100),
            opacity: 0.7,
            text_excerpt: "Key point".into(),
            note: "Initial note".into(),
            author: "Alex".into(),
            created_at: Utc::now(),
            replies: Vec::new(),
            layer_id: None,
            custom_fields: HashMap::new(),
        });
        assert!(set_markup_review_status(&mut nb, 0, tm_id, "Accepted"));
        assert_eq!(
            nb.pages[0].text_markups[0]
                .custom_fields
                .get("ReviewStatus")
                .map(String::as_str),
            Some("Accepted")
        );
        assert!(!set_markup_review_status(&mut nb, 0, tm_id, "Unknown"));
        assert!(update_markup_note(&mut nb, 0, tm_id, "Revised note".into()));
        assert_eq!(nb.pages[0].text_markups[0].note, "Revised note");
        assert!(add_reply_to_annotation(
            &mut nb.pages[0],
            tm_id,
            "Sam",
            "Looks good"
        ));
        assert!(set_markup_review_status(&mut nb, 0, tm_id, ""));
        assert!(
            !nb.pages[0].text_markups[0]
                .custom_fields
                .contains_key("ReviewStatus")
        );
        assert!(set_markup_review_status(&mut nb, 0, tm_id, "Completed"));
        let summary = export_comment_summary_pdf(&nb, "NotesReview").unwrap();
        assert!(summary.starts_with(b"%PDF-"));
        let extracted = crate::engine::pdf_text::text_of_file(summary).unwrap();
        assert!(extracted.contains("Comment summary"), "{extracted}");
        assert!(extracted.contains("Revised note"), "{extracted}");
        assert!(extracted.contains("Completed"), "{extracted}");
        assert!(extracted.contains("Looks good"), "{extracted}");
    }
}
