//! Interoperable PDF review annotations (ISO 32000 markup and reply dictionaries).
use super::*;
use crate::model::ink::TextMarkupKind;

fn rect([x0, y0, x1, y1]: [f32; 4], h: f32) -> [f32; 4] {
    [
        x0.min(x1) * PT_PER_MM,
        h - y0.max(y1) * PT_PER_MM,
        x0.max(x1) * PT_PER_MM,
        h - y0.min(y1) * PT_PER_MM,
    ]
}

fn array(rect: [f32; 4]) -> Vec<Object> {
    rect.map(Object::from).to_vec()
}

pub(super) fn append(
    doc: &mut Document,
    page: &Page,
    page_id: ObjectId,
    h: f32,
    ocg_tags: &HashMap<uuid::Uuid, String>,
    ocg_props: &Dictionary,
    refs: &mut Vec<Object>,
) {
    let color = |c: RgbaColor| rgb_operands(c.r, c.g, c.b);
    let pdf_text = super::super::pdf_files::pdf_text;
    let covered = |r: [f32; 4]| {
        let a = Aabb::from_rect(r[0], r[1], r[2] - r[0], r[3] - r[1]);
        page.redactions.iter().filter(|r| r.applied).any(|red| {
            let [x0, y0, x1, y1] = red.rect_mm;
            a.intersects(&Aabb::from_rect(
                x0.min(x1),
                y0.min(y1),
                (x1 - x0).abs(),
                (y1 - y0).abs(),
            ))
        })
    };
    let mut add = |mut annot: Dictionary, layer: Option<uuid::Uuid>| {
        if let Some(oc) = layer
            .and_then(|id| ocg_tags.get(&id))
            .and_then(|tag| ocg_props.get(tag.as_bytes()).ok())
        {
            annot.set("OC", oc.clone());
        }
        annot.set("Type", "Annot");
        annot.set("P", page_id);
        let id = doc.add_object(annot);
        refs.push(Object::Reference(id));
        id
    };
    for mark in &page.text_markups {
        let quads: Vec<_> = mark
            .quads_mm
            .iter()
            .copied()
            .filter(|q| q.iter().all(|v| v.is_finite()))
            .map(|[a, b, c, d]| [a.min(c), b.min(d), a.max(c), b.max(d)])
            .filter(|q| q[0] < q[2] && q[1] < q[3])
            .collect();
        if quads.is_empty() || quads.iter().any(|q| covered(*q)) {
            continue;
        }
        let bounds = quads.iter().fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |a, q| {
                [
                    a[0].min(q[0]),
                    a[1].min(q[1]),
                    a[2].max(q[2]),
                    a[3].max(q[3]),
                ]
            },
        );
        let bounds = rect(bounds, h);
        // Acrobat and other readers conventionally use upper-left, upper-right, lower-left, lower-right.
        let points: Vec<Object> = quads
            .iter()
            .flat_map(|q| {
                let [l, b, r, t] = rect(*q, h);
                [l, t, r, t, l, b, r, b].map(Object::from)
            })
            .collect();
        let subtype = match mark.kind {
            TextMarkupKind::Highlight => "Highlight",
            TextMarkupKind::Underline => "Underline",
            TextMarkupKind::Strikeout => "StrikeOut",
            TextMarkupKind::Squiggly => "Squiggly",
        };
        let id = add(
            dictionary! {
                "Subtype" => subtype, "Rect" => array(bounds), "QuadPoints" => points,
                "C" => color(mark.color), "CA" => mark.opacity.clamp(0.,1.), "F" => 4,
                "NM" => pdf_text(&mark.id.to_string()), "T" => pdf_text(&mark.author),
                "Contents" => pdf_text(&mark.note),
                "M" => pdf_text(&mark.created_at.format("D:%Y%m%d%H%M%SZ").to_string())
            },
            mark.layer_id,
        );
        for reply in &mark.replies {
            add(
                dictionary! {
                    "Subtype" => "Text", "Rect" => array(bounds), "IRT" => id, "RT" => "R",
                    "F" => 4,
                    "NM" => pdf_text(&reply.id.to_string()), "T" => pdf_text(&reply.author),
                    "Contents" => pdf_text(&reply.body),
                    "M" => pdf_text(&reply.created_at.format("D:%Y%m%d%H%M%SZ").to_string())
                },
                mark.layer_id,
            );
        }
        if let Some(status) = mark.custom_fields.get("ReviewStatus") {
            let normalized = match status.trim().to_ascii_lowercase().as_str() {
                "accepted" => Some("Accepted"),
                "rejected" => Some("Rejected"),
                "cancelled" | "canceled" => Some("Cancelled"),
                "completed" => Some("Completed"),
                _ => None,
            };
            if let Some(state) = normalized {
                let author = if mark.author.trim().is_empty() {
                    "NoteTypeSys"
                } else {
                    mark.author.trim()
                };
                let state_id = uuid::Uuid::new_v4().to_string();
                add(
                    dictionary! {
                        "Subtype" => "Text", "Rect" => array(bounds), "IRT" => id,
                        "StateModel" => Object::string_literal("Review"),
                        "State" => Object::string_literal(state),
                        "F" => 4,
                        "NM" => pdf_text(&state_id), "T" => pdf_text(author),
                        "Contents" => pdf_text(state),
                        "M" => pdf_text(&mark.created_at.format("D:%Y%m%d%H%M%SZ").to_string())
                    },
                    mark.layer_id,
                );
            }
        }
    }
    let now_pdf = chrono::Utc::now().format("D:%Y%m%d%H%M%SZ").to_string();
    for note in &page.sticky_notes {
        let r = [note.x, note.y, note.x + note.width, note.y + note.height];
        if r.iter().any(|v| !v.is_finite()) || covered(r) {
            continue;
        }
        // The note card itself is already painted in the page content. Use a compact annotation
        // icon at its top-left for interoperable popups without covering the entire card.
        let bounds = rect(
            [r[0], r[1], (r[0] + 5.).min(r[2]), (r[1] + 5.).min(r[3])],
            h,
        );
        let id = add(
            dictionary! {
                "Subtype" => "Text", "Rect" => array(bounds), "Name" => "Comment",
                "F" => 4,
                "C" => color(note.color), "NM" => pdf_text(&note.id.to_string()),
                "T" => pdf_text("NoteTypeSys"),
                "Subj" => pdf_text(&note.title), "Contents" => pdf_text(&note.text),
                "M" => pdf_text(&now_pdf)
            },
            note.layer_id,
        );
        for reply in &note.comments {
            let reply_date = chrono::DateTime::parse_from_rfc3339(&reply.timestamp)
                .map(|dt| {
                    dt.with_timezone(&chrono::Utc)
                        .format("D:%Y%m%d%H%M%SZ")
                        .to_string()
                })
                .unwrap_or_else(|_| now_pdf.clone());
            add(
                dictionary! {
                    "Subtype" => "Text", "Rect" => array(bounds), "IRT" => id, "RT" => "R",
                    "F" => 4,
                    "NM" => pdf_text(&reply.id.to_string()), "T" => pdf_text(&reply.author),
                    "Contents" => pdf_text(&reply.body),
                    "M" => pdf_text(&reply_date)
                },
                note.layer_id,
            );
        }
    }
}
