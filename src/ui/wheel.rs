//! Wheels that turn under the finger, to set a time without typing: drag, throw, scroll, tap a row or
//! use the arrow keys. They run on past the end and always stop on a row.

use egui::{Align2, CursorIcon, FontId, Id, Key, Margin, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::motion;
use super::theme::{fill_control, semibold_family, text_muted, text_primary};

const ROW: f32 = 30.0;
/// Rows on each side of the chosen one.
const SIDE: f32 = 2.0;
/// Rows a second from which on it runs on by itself.
const THROWN: f32 = 2.0;

#[derive(Clone, Copy, Debug)]
struct Turn {
    /// In rows, and not limited to the rows there are: a full turn is a full turn.
    at: f32,
    to: f32,
    speed: f32,
    /// What it stood for last, to notice a change from outside.
    value: usize,
}

/// The row nearest to `at` that stands for `value`.
fn nearest(at: f32, value: usize, count: usize) -> f32 {
    let n = count as f32;
    let turns = ((at - value as f32) / n).round();
    turns.mul_add(n, value as f32)
}

fn value_at(at: f32, count: usize) -> usize {
    (at.round() as i64).rem_euclid(count as i64) as usize
}

/// Where a throw ends: friction takes away most of the speed in a quarter of a second.
fn landing(at: f32, speed: f32) -> f32 {
    (at + speed * 0.25).round()
}

pub fn wheel(
    ui: &mut Ui,
    id: Id,
    value: &mut usize,
    count: usize,
    wide: f32,
    name: impl Fn(usize) -> String,
) -> bool {
    let size = vec2(wide, ROW * (SIDE * 2.0 + 1.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let r = ui.interact(rect, id, Sense::click_and_drag());
    let fresh = Turn {
        at: *value as f32,
        to: *value as f32,
        speed: 0.0,
        value: *value,
    };
    let mut t = ui.data(|d| d.get_temp(id)).unwrap_or(fresh);
    if t.value != *value {
        t.to = nearest(t.at, *value, count);
    }
    let mut held = r.dragged();
    let dt = ui.input(|i| i.stable_dt.clamp(0.001, 0.05));
    if r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let by = -r.drag_delta().y / ROW;
        t.at += by;
        t.to = t.at.round();
        t.speed = t.speed.mul_add(0.6, by / dt * 0.4);
    } else if r.drag_stopped() {
        let far = t.speed.abs() > THROWN;
        t.to = if far {
            landing(t.at, t.speed)
        } else {
            t.at.round()
        };
        t.speed = 0.0;
    } else if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
        let turned = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        if turned != 0.0 {
            // Small steps add up: it does not swing back between two of them.
            held = true;
            t.at -= turned / ROW;
            t.to = t.at.round();
        }
    }
    if r.clicked()
        && let Some(p) = r.interact_pointer_pos()
    {
        t.to += ((p.y - rect.center().y) / ROW).round();
    }
    if r.has_focus() {
        let keys = [(Key::ArrowUp, -1.0), (Key::ArrowDown, 1.0)];
        let step = ui.input_mut(|i| {
            let pressed = |(k, by)| i.consume_key(egui::Modifiers::NONE, k).then_some(by);
            keys.into_iter().filter_map(pressed).sum::<f32>()
        });
        t.to += step;
    }
    if held {
        motion::jump(ui.ctx(), id.with("turn"), t.at);
    } else {
        t.at = motion::spring_to(ui.ctx(), id.with("turn"), t.to, 0.32, 0.9);
    }
    // Where it is going counts at once, so nobody has to wait for it to come to rest.
    let now = value_at(if held { t.at } else { t.to }, count);
    let changed = now != *value;
    *value = now;
    t.value = now;
    ui.data_mut(|d| d.insert_temp(id, t));

    let line = Rect::from_center_size(rect.center(), vec2(wide, ROW));
    ui.painter().rect_filled(line, 8.0, fill_control());
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let first = (t.at - SIDE - 1.0).ceil() as i64;
    for row in first..=first + (SIDE * 2.0) as i64 + 2 {
        let off = row as f32 - t.at;
        // Rows lie on a drum: towards the edge they turn away.
        let angle = off * 0.5;
        if angle.abs() >= std::f32::consts::FRAC_PI_2 {
            continue;
        }
        let y = angle.sin() * ROW * 2.05;
        let near = (1.0 - off.abs()).clamp(0.0, 1.0);
        let seen = angle.cos().powi(2) * near.mul_add(0.3, 0.7);
        let ink = if near > 0.5 {
            text_primary()
        } else {
            text_muted()
        };
        let font = FontId::new(near.mul_add(2.0, 15.0), semibold_family());
        p.text(
            pos2(rect.center().x, rect.center().y + y),
            Align2::CENTER_CENTER,
            name(value_at(row as f32, count)),
            font,
            ink.gamma_multiply(seen),
        );
    }
    let said = name(*value);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, &said));
    changed
}

/// Hours and minutes side by side, in steps of five minutes. An odd minute stays until its wheel is
/// turned.
pub fn time(ui: &mut Ui, id: Id, min: &mut u16, h12: bool) -> bool {
    let (mut hour, mut five) = (usize::from(*min / 60), usize::from(*min % 60 / 5));
    let mut changed = false;
    egui::Frame::new()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            ui.horizontal(|ui| {
                let hours = |h: usize| match h {
                    _ if !h12 => format!("{h:02}"),
                    0 | 12 => "12".to_owned(),
                    h => format!("{}", h % 12),
                };
                if wheel(ui, id.with("h"), &mut hour, 24, 56.0, hours) {
                    *min = hour as u16 * 60 + *min % 60;
                    changed = true;
                }
                if wheel(ui, id.with("m"), &mut five, 12, 56.0, |m| {
                    format!("{:02}", m * 5)
                }) {
                    *min = hour as u16 * 60 + five as u16 * 5;
                    changed = true;
                }
                if h12 {
                    let mut half = usize::from(hour >= 12);
                    let names = ["AM", "PM"];
                    if wheel(ui, id.with("half"), &mut half, 2, 48.0, |i| names[i].into()) {
                        *min = (*min + 720) % 1440;
                        changed = true;
                    }
                }
            });
        });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_the_short_way_round() {
        assert_eq!(nearest(23.0, 0, 24), 24.0);
        assert_eq!(nearest(0.0, 23, 24), -1.0);
        assert_eq!(nearest(47.6, 1, 24), 49.0);
        assert_eq!(value_at(-1.0, 24), 23);
        assert_eq!(value_at(24.4, 24), 0);
    }

    #[test]
    fn a_throw_ends_on_a_row() {
        assert_eq!(landing(3.2, 12.0), 6.0);
        assert_eq!(landing(3.2, -12.0), 0.0);
    }

    #[test]
    fn scrolling_sets_the_hour_and_keeps_an_odd_minute() {
        let ctx = egui::Context::default();
        let mut min = 9 * 60 + 7;
        for i in 0..30 {
            let mut events = vec![egui::Event::PointerMoved(pos2(30.0, 80.0))];
            if i == 4 {
                events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -2.0 * ROW),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                });
            }
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                time(ui, Id::unique("t"), &mut min, false);
            });
            out.textures_delta.clear();
        }
        assert_eq!(min, 11 * 60 + 7);
    }
}
