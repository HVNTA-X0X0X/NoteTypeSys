//! Dev check for `NOTESYS_LEVELS=1`: reads the shapes drawn this frame and reports, once each,
//! text that is not vertically centred in its button or not in line with the text beside it.

use std::cell::RefCell;
use std::sync::OnceLock;

use egui::{Rect, Shape};

struct Line {
    text: String,
    rect: Rect,
    baseline: f32,
    /// Position in the paint order.
    at: usize,
}

fn collect(
    shape: &Shape,
    clip: Rect,
    at: usize,
    lines: &mut Vec<Line>,
    boxes: &mut Vec<(usize, Rect)>,
) {
    match shape {
        Shape::Vec(v) => {
            for s in v {
                collect(s, clip, at, lines, boxes);
            }
        }
        Shape::Rect(r) if r.brush.is_some() => icon(r.rect, clip, at, lines),
        Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
            icon(m.calc_bounds(), clip, at, lines);
        }
        // Checkboxes and other small square marks.
        Shape::Rect(r)
            if (14.0..=22.0).contains(&r.rect.width())
                && (r.rect.width() - r.rect.height()).abs() < 1.0 =>
        {
            icon(r.rect, clip, at, lines);
        }
        Shape::Rect(r) if (16.0..=48.0).contains(&r.rect.height()) && clip.intersects(r.rect) => {
            boxes.push((at, r.rect.intersect(clip)));
        }
        Shape::Text(t) if t.angle == 0.0 && t.galley.rows.len() == 1 => {
            let rect = t.galley.rect.translate(t.pos.to_vec2());
            let text = t.galley.text().trim();
            let row = &t.galley.rows[0];
            if let Some(g) = row.glyphs.first()
                && clip.contains_rect(rect.shrink(1.0))
                && text.chars().any(char::is_alphanumeric)
            {
                lines.push(Line {
                    text: text.chars().take(40).collect(),
                    rect,
                    baseline: t.pos.y + row.pos.y + g.pos.y,
                    at,
                });
            }
        }
        _ => {}
    }
}

fn icon(rect: Rect, clip: Rect, at: usize, lines: &mut Vec<Line>) {
    let size = 10.0..=32.0;
    if clip.contains_rect(rect) && size.contains(&rect.width()) && size.contains(&rect.height()) {
        lines.push(Line {
            text: "(icon)".into(),
            rect,
            baseline: f32::NAN,
            at,
        });
    }
}

/// Text centres further apart than this are visible; further than `FAR` is a deliberate layout.
const NEAR: f32 = 1.3;
const FAR: f32 = 7.0;

fn faults(lines: &[Line], boxes: &[(usize, Rect)]) -> Vec<String> {
    let mut out = Vec::new();
    let off = |d: f32| (NEAR..FAR).contains(&d.abs());
    for (i, l) in lines.iter().enumerate() {
        let home = boxes
            .iter()
            .filter(|(at, b)| *at <= l.at && b.contains_rect(l.rect.shrink2(egui::vec2(0.0, 3.0))))
            .min_by(|a, b| a.1.area().total_cmp(&b.1.area()));
        if let Some((_, b)) = home {
            let stacked = lines.iter().enumerate().any(|(j, o)| {
                j != i
                    && b.contains(o.rect.center())
                    && !o.rect.y_range().contains(l.rect.center().y)
            });
            let d = l.rect.center().y - b.center().y;
            if off(d) && !stacked {
                out.push(format!("box  {d:+.1} px  '{}'  box {b:.0?}", l.text));
                continue;
            }
        }
        for o in &lines[i + 1..] {
            let (a, b) = if l.rect.left() <= o.rect.left() {
                (l, o)
            } else {
                (o, l)
            };
            let gap = b.rect.left() - a.rect.right();
            let d = b.rect.center().y - a.rect.center().y;
            let in_line = (a.baseline - b.baseline).abs() < 0.8;
            if (0.0..48.0).contains(&gap) && off(d) && !in_line {
                out.push(format!(
                    "row  {d:+.1} px  '{}' | '{}'  at {:.0?}",
                    a.text, b.text, b.rect.min
                ));
            }
        }
    }
    out
}

/// Call after the frame is drawn.
pub fn run(ctx: &egui::Context) {
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("NOTESYS_LEVELS").is_ok()) {
        return;
    }
    thread_local! {
        static SEEN: RefCell<std::collections::BTreeSet<String>> = const { RefCell::new(std::collections::BTreeSet::new()) };
    }
    let layers: Vec<_> = ctx.memory(|m| m.layer_ids().collect());
    for layer in layers {
        let (mut lines, mut boxes) = (Vec::new(), Vec::new());
        ctx.graphics(|g| {
            for (at, s) in g
                .get(layer)
                .into_iter()
                .flat_map(|l| l.all_entries())
                .enumerate()
            {
                collect(&s.shape, s.clip_rect, at, &mut lines, &mut boxes);
            }
        });
        for f in faults(&lines, &boxes) {
            if SEEN.with(|s| s.borrow_mut().insert(f.clone())) {
                eprintln!("LEVEL {f}");
            }
        }
    }
}
