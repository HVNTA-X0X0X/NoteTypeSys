//! Handwriting inside a Knowledge page: a sheet to draw on. The drawing is a picture, so it shows in
//! every app, and carries its strokes with it, so it can be changed again here.

use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use resvg::tiny_skia as sk;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, segmented};
use crate::engine::knowledge_blocks as files;

/// Size of the sheet in its own units, and how many pixels a unit has in the picture.
const SHEET: Vec2 = vec2(720.0, 420.0);
const SCALE: f32 = 2.0;
const KEY: &[u8] = b"notesys-ink\0";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Line {
    color: [u8; 3],
    width: f32,
    /// Across, down, and how hard.
    points: Vec<[f32; 3]>,
}

#[derive(Default)]
struct Sheet {
    block: Uuid,
    lines: Vec<Line>,
    undone: Vec<Line>,
    pen: usize,
    wide: u8,
    rub: bool,
    now: Option<Line>,
    problem: String,
}

const PENS: [[u8; 3]; 5] = [
    [29, 29, 31],
    [10, 132, 255],
    [255, 59, 48],
    [52, 199, 89],
    [255, 149, 0],
];

fn sheet_id() -> Id {
    Id::unique("knowledge_drawing")
}

/// Asks for a new drawing in this block, or to change the one that is there.
pub fn open(ctx: &egui::Context, block: Uuid, name: &str) {
    let lines = files::stored_file(name)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| strokes_of(&b))
        .unwrap_or_default();
    let sheet = Sheet {
        block,
        lines,
        wide: 1,
        ..Default::default()
    };
    ctx.data_mut(|d| {
        d.insert_temp(
            sheet_id(),
            std::sync::Arc::new(egui::mutex::Mutex::new(sheet)),
        )
    });
}

pub fn is_drawing(name: &str) -> bool {
    name.starts_with("drawing-")
        || files::stored_file(name)
            .and_then(|p| std::fs::read(p).ok())
            .is_some_and(|b| strokes_of(&b).is_some())
}

fn width_of(line: &Line, hard: f32) -> f32 {
    line.width * (0.55 + 0.9 * hard.clamp(0.0, 1.0))
}

fn picture(lines: &[Line]) -> Result<Vec<u8>, String> {
    // Only as high as what is drawn, with some room.
    let low = lines.iter().flat_map(|l| &l.points).map(|p| p[1]);
    let h = (low.fold(80.0, f32::max) + 24.0).min(SHEET.y);
    let (w, h) = ((SHEET.x * SCALE) as u32, (h * SCALE) as u32);
    let mut map = sk::Pixmap::new(w, h).ok_or(crate::i18n::say("The drawing has no size"))?;
    map.fill(sk::Color::WHITE);
    let by = sk::Transform::from_scale(SCALE, SCALE);
    for line in lines {
        let mut paint = sk::Paint::default();
        let [r, g, b] = line.color;
        paint.set_color_rgba8(r, g, b, 255);
        paint.anti_alias = true;
        if let [p] = line.points[..] {
            if let Some(dot) = sk::PathBuilder::from_circle(p[0], p[1], width_of(line, p[2]) / 2.0)
            {
                map.fill_path(&dot, &paint, sk::FillRule::Winding, by, None);
            }
            continue;
        }
        for two in line.points.windows(2) {
            let mut path = sk::PathBuilder::new();
            path.move_to(two[0][0], two[0][1]);
            path.line_to(two[1][0], two[1][1]);
            if let Some(path) = path.finish() {
                let stroke = sk::Stroke {
                    width: width_of(line, (two[0][2] + two[1][2]) / 2.0),
                    line_cap: sk::LineCap::Round,
                    ..Default::default()
                };
                map.stroke_path(&path, &paint, &stroke, by, None);
            }
        }
    }
    let png = map.encode_png().map_err(|e| e.to_string())?;
    let ink = serde_json::to_vec(lines).map_err(|e| e.to_string())?;
    Ok(with_ink(&png, &ink))
}

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |mut c, b| {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                c >> 1 ^ 0xedb8_8320
            } else {
                c >> 1
            };
        }
        c
    })
}

/// Puts the strokes into the picture as a text that viewers pass over, before its last 12 bytes.
fn with_ink(png: &[u8], ink: &[u8]) -> Vec<u8> {
    let (body, end) = png.split_at(png.len() - 12);
    let part = [b"tEXt", KEY, ink].concat();
    let len = (part.len() - 4) as u32;
    [
        body,
        &len.to_be_bytes(),
        &part,
        &crc(&part).to_be_bytes(),
        end,
    ]
    .concat()
}

fn strokes_of(png: &[u8]) -> Option<Vec<Line>> {
    let mut rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let body = rest.get(8..8usize.checked_add(len)?)?;
        if &rest[4..8] == b"tEXt"
            && let Some(ink) = body.strip_prefix(KEY)
        {
            let lines: Vec<Line> = serde_json::from_slice(ink).ok()?;
            return Some(lines.into_iter().filter(|l| !l.points.is_empty()).collect());
        }
        rest = rest.get(12 + len..)?;
    }
    None
}

fn near(line: &Line, at: Pos2) -> bool {
    let reach = 7.0 + line.width;
    let far = |p: &[f32; 3]| pos2(p[0], p[1]).distance_sq(at) > reach * reach;
    !line.points.iter().all(far)
}

fn paint(ui: &Ui, rect: Rect, line: &Line) {
    let at = |p: &[f32; 3]| rect.min + vec2(p[0], p[1]) * (rect.width() / SHEET.x);
    let by = rect.width() / SHEET.x;
    let [r, g, b] = line.color;
    let color = Color32::from_rgb(r, g, b);
    if let [p] = &line.points[..] {
        ui.painter()
            .circle_filled(at(p), width_of(line, p[2]) * by / 2.0, color);
    }
    for two in line.points.windows(2) {
        let w = width_of(line, (two[0][2] + two[1][2]) / 2.0) * by;
        ui.painter()
            .line_segment([at(&two[0]), at(&two[1])], Stroke::new(w, color));
        ui.painter().circle_filled(at(&two[1]), w / 2.0, color);
    }
}

fn draw(ui: &mut Ui, s: &mut Sheet) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w * SHEET.y / SHEET.x), Sense::drag());
    let edge = Stroke::new(1.0_f32, border_subtle());
    ui.painter()
        .rect(rect, 12, Color32::WHITE, edge, egui::StrokeKind::Inside);
    let hard = ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::Touch { force, .. } => *force,
            _ => None,
        })
    });
    if let Some(at) = resp.interact_pointer_pos() {
        let p = (at - rect.min) * (SHEET.x / rect.width());
        let p = pos2(p.x.clamp(0.0, SHEET.x), p.y.clamp(0.0, SHEET.y));
        if s.rub {
            s.lines.retain(|l| !near(l, p));
        } else {
            let color = PENS[s.pen];
            let width = [1.6, 2.8, 5.0][usize::from(s.wide.min(2))];
            let line = s.now.get_or_insert_with(|| Line {
                color,
                width,
                points: Vec::new(),
            });
            let new = [p.x, p.y, hard.unwrap_or(0.5)];
            let last = line.points.last().copied();
            if last.is_none_or(|l| pos2(l[0], l[1]).distance_sq(p) > 0.6) {
                // The mean with the point before takes the shake out.
                let new = last.map_or(new, |l| [0, 1, 2].map(|i| l[i] * 0.35 + new[i] * 0.65));
                line.points.push(new);
            }
        }
        ui.ctx().request_repaint();
    } else if let Some(line) = s.now.take() {
        s.lines.push(line);
        s.undone.clear();
    }
    for line in s.lines.iter().chain(&s.now) {
        paint(ui, rect, line);
    }
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    type Shared = std::sync::Arc<egui::mutex::Mutex<Sheet>>;
    let Some(shared) = ctx.data(|d| d.get_temp::<Shared>(sheet_id())) else {
        return;
    };
    let mut s = shared.lock();
    let out = super::widgets::sheet(ctx, "drawing", "Drawing", "Done", 760.0, 640.0, |ui| {
        ui.horizontal(|ui| {
            for (i, [r, g, b]) in PENS.into_iter().enumerate() {
                let (at, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                let on = s.pen == i && !s.rub;
                let size = if on { 10.0 } else { 7.0 };
                ui.painter()
                    .circle_filled(at.center(), size, Color32::from_rgb(r, g, b));
                if on {
                    let ring = Stroke::new(1.5_f32, accent_color());
                    ui.painter().circle_stroke(at.center(), 11.5, ring);
                }
                if resp.clicked() {
                    (s.pen, s.rub) = (i, false);
                }
            }
            ui.push_id("wide", |ui| {
                segmented(
                    ui,
                    &mut s.wide,
                    &[
                        (0, crate::i18n::say("Fine")),
                        (1, crate::i18n::say("Medium")),
                        (2, crate::i18n::say("Broad")),
                    ],
                );
            });
            ui.push_id("tool", |ui| {
                segmented(
                    ui,
                    &mut s.rub,
                    &[
                        (false, crate::i18n::say("Pen")),
                        (true, crate::i18n::say("Eraser")),
                    ],
                );
            });
            if action_button(ui, None, crate::i18n::say("Undo"), false).clicked()
                && let Some(l) = s.lines.pop()
            {
                s.undone.push(l);
            }
            if action_button(ui, None, crate::i18n::say("Redo"), false).clicked()
                && let Some(l) = s.undone.pop()
            {
                s.lines.push(l);
            }
        });
        ui.add_space(8.0);
        draw(ui, &mut s);
        if !s.problem.is_empty() {
            ui.colored_label(ACCENT_DANGER, &s.problem);
        }
    });
    if out.done && !s.lines.is_empty() {
        let kept = picture(&s.lines)
            .and_then(|png| files::store_bytes("drawing.png", &png).map_err(|e| e.to_string()));
        match kept {
            Ok(name) => {
                let ks = &mut app.knowledge_space;
                let blocks = ks.notes.iter_mut().find_map(|n| {
                    let at = n.blocks.iter().position(|b| b.id == s.block)?;
                    Some((n, at))
                });
                if let Some((note, at)) = blocks {
                    note.blocks[at].kind =
                        crate::engine::knowledge_standalone::NotionBlockKind::Image;
                    note.blocks[at].details = name;
                    note.sync_body_from_blocks();
                    note.updated_at = chrono::Utc::now();
                    ks.dirty = true;
                }
            }
            Err(e) => {
                s.problem = crate::i18n::fill("The drawing could not be kept: {e}", &[&e]);
                return;
            }
        }
    }
    if out.done || out.cancel {
        ctx.data_mut(|d| d.remove::<Shared>(sheet_id()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_is_a_picture_that_can_be_changed_again() {
        let line = |points| Line {
            color: [255, 59, 48],
            width: 4.0,
            points,
        };
        let lines = vec![
            line(vec![[10.0, 10.0, 0.5], [200.0, 50.0, 1.0]]),
            line(vec![[300.0, 100.0, 0.5]]),
        ];
        let png = picture(&lines).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (1440, 248));
        assert_eq!(image.get_pixel(600, 200).0, [255, 59, 48, 255]);
        assert_eq!(strokes_of(&png), Some(lines));
        assert_eq!(crc(b"IEND"), 0xae42_6082);
        for i in 0..png.len().min(400) {
            strokes_of(&png[..i]);
        }
    }
}
