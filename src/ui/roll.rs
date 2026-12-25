//! Numbers that roll. Each digit turns the short way to its new value; the rest of the text stays put.

use egui::{Align2, Color32, Context, FontId, Id, Painter, Pos2, Rect, pos2, vec2};

use super::motion;

#[derive(Clone, Default)]
struct Wheels {
    value: i64,
    /// Where each wheel is heading, counted from the last digit. Grows past 9 so that a spring
    /// toward it always turns the right way.
    aim: Vec<f32>,
}

/// The next aim for a wheel at `aim` that should show `digit`, turning up or down.
fn turn(aim: f32, digit: i64, up: bool) -> f32 {
    let step = (digit - aim.round() as i64).rem_euclid(10) as f32;
    if up || step == 0.0 {
        aim + step
    } else {
        aim + step - 10.0
    }
}

/// Paint `value` followed by `suffix`, aligned on `at`. Returns where it was drawn.
#[expect(clippy::too_many_arguments)]
pub fn number(
    ctx: &Context,
    p: &Painter,
    id: Id,
    at: Pos2,
    align: Align2,
    value: i64,
    suffix: &str,
    font: &FontId,
    color: Color32,
) -> Rect {
    let digits: Vec<i64> = value
        .unsigned_abs()
        .to_string()
        .bytes()
        .rev()
        .map(|b| i64::from(b - b'0'))
        .collect();
    let mut wheels = ctx
        .data(|d| d.get_temp::<Wheels>(id))
        .unwrap_or_else(|| Wheels {
            value,
            aim: digits.iter().map(|d| *d as f32).collect(),
        });
    if wheels.value != value {
        let up = value > wheels.value;
        for (i, d) in digits.iter().enumerate() {
            match wheels.aim.get_mut(i) {
                Some(aim) => *aim = turn(*aim, *d, up),
                None => wheels.aim.push(*d as f32),
            }
        }
        wheels.aim.truncate(digits.len());
        wheels.value = value;
        ctx.data_mut(|d| d.insert_temp(id, wheels.clone()));
    } else if wheels.aim.len() == digits.len() {
        ctx.data_mut(|d| d.insert_temp(id, wheels.clone()));
    }

    let cell = p.layout_no_wrap("0".into(), font.clone(), color).size();
    let sign = if value < 0 { "\u{2212}" } else { "" };
    let lead = p.layout_no_wrap(sign.into(), font.clone(), color);
    let tail = p.layout_no_wrap(suffix.into(), font.clone(), color);
    let size = vec2(
        lead.size().x + cell.x * digits.len() as f32 + tail.size().x,
        cell.y,
    );
    let rect = align.anchor_size(at, size);
    p.galley(rect.min, lead.clone(), color);
    for (i, aim) in wheels.aim.iter().enumerate() {
        let v = motion::spring_to(ctx, id.with(("wheel", i)), *aim, 0.42, 1.0);
        let x = rect.right() - tail.size().x - cell.x * (i as f32 + 0.5);
        let low = v.floor();
        for (n, y) in [(low, low - v), (low + 1.0, low + 1.0 - v)] {
            // Fades out as it leaves, so nothing is cut by a hard edge.
            let seen = (1.0 - y.abs() * 1.25).clamp(0.0, 1.0);
            if seen > 0.0 {
                p.text(
                    pos2(x, rect.center().y + y * cell.y * 0.8),
                    Align2::CENTER_CENTER,
                    (n as i64).rem_euclid(10),
                    font.clone(),
                    color.gamma_multiply(seen),
                );
            }
        }
    }
    p.galley(pos2(rect.right() - tail.size().x, rect.top()), tail, color);
    rect
}

#[cfg(test)]
mod tests {
    use super::turn;

    #[test]
    fn a_wheel_turns_in_the_direction_the_number_moves() {
        assert_eq!(turn(9.0, 0, true), 10.0);
        assert_eq!(turn(10.0, 9, false), 9.0);
        assert_eq!(turn(3.0, 3, true), 3.0);
        assert_eq!(turn(-1.0, 2, true), 2.0);
        assert_eq!(turn(2.0, 8, false), -2.0);
    }
}
