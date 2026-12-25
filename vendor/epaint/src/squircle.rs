//! NoteTypeSys: corners with continuous curvature (G2), in place of quarter circles.
//!
//! The curvature is zero where a corner leaves the straight side, rises with the square of the way and
//! is even in the middle, so no join can be seen. The corner starts [`REACH`] radii before the tip and
//! passes its middle where the circle does, which makes it the corner Apple draws, to 0.4 % of the radius.
//!
//! All four curves of the table turn by the same angle at the same index. A mix of them therefore
//! turns by that angle too, and its radius of curvature is the mix of theirs: any mix is as smooth as
//! what went in. That is how a corner gets along with a side that is too short for its full reach, up
//! to a capsule, whose ends ease only into the long sides, and a circle, which stays one.

use emath::{Pos2, vec2};

/// How much further than a circle's a corner reaches along a side that is long enough.
pub const REACH: f32 = 1.516_390;

/// Points of the corner between the directions right and down, about the centre of the circle, for the
/// radius 1: of the circle, of a corner that eases into both sides, and of one that eases only into
/// the side it starts at.
#[rustfmt::skip]
const CURVES: [[f32; 6]; 33] = [
    [1.000000, 0.000000, 1.000000, -0.516390, 1.000000, -0.516390],
    [1.000000, 0.000961, 0.999970, -0.391382, 0.999971, -0.394157],
    [0.999974, 0.007253, 0.999555, -0.271162, 0.999565, -0.276607],
    [0.999748, 0.022468, 0.997992, -0.158912, 0.998036, -0.166849],
    [0.998847, 0.048013, 0.994471, -0.055955, 0.994594, -0.066178],
    [0.996490, 0.083710, 0.988390, 0.037737, 0.988647, 0.025434],
    [0.991703, 0.128552, 0.979398, 0.122821, 0.979856, 0.108629],
    [0.983446, 0.181199, 0.967357, 0.200122, 0.968082, 0.184213],
    [0.970718, 0.240221, 0.952268, 0.270416, 0.953328, 0.252947],
    [0.952704, 0.303898, 0.934318, 0.334084, 0.935352, 0.316590],
    [0.929821, 0.368012, 0.913148, 0.393398, 0.912886, 0.379534],
    [0.902629, 0.430420, 0.887991, 0.451134, 0.886189, 0.440805],
    [0.871254, 0.490833, 0.858965, 0.507025, 0.855386, 0.500117],
    [0.835841, 0.548972, 0.826203, 0.560811, 0.820619, 0.557195],
    [0.796554, 0.604567, 0.789858, 0.612244, 0.782049, 0.611777],
    [0.753577, 0.657360, 0.750098, 0.661084, 0.739855, 0.663607],
    [0.707107, 0.707107, 0.707107, 0.707107, 0.694232, 0.712447],
    [0.657360, 0.753577, 0.661084, 0.750098, 0.645392, 0.758070],
    [0.604567, 0.796554, 0.612244, 0.789858, 0.593562, 0.800264],
    [0.548972, 0.835841, 0.560811, 0.826203, 0.538980, 0.838834],
    [0.490833, 0.871254, 0.507025, 0.858965, 0.481902, 0.873601],
    [0.430420, 0.902629, 0.451134, 0.887991, 0.422590, 0.904404],
    [0.368012, 0.929821, 0.393398, 0.913148, 0.361319, 0.931101],
    [0.303898, 0.952704, 0.334084, 0.934318, 0.298375, 0.953567],
    [0.240221, 0.970718, 0.270416, 0.952268, 0.235859, 0.971252],
    [0.181199, 0.983446, 0.200122, 0.967357, 0.177913, 0.983748],
    [0.128552, 0.991703, 0.122821, 0.979398, 0.126225, 0.991854],
    [0.083710, 0.996490, 0.037737, 0.988390, 0.082201, 0.996554],
    [0.048013, 0.998847, -0.055955, 0.994471, 0.047155, 0.998868],
    [0.022468, 0.999748, -0.158912, 0.997992, 0.022075, 0.999752],
    [0.007253, 0.999974, -0.271162, 0.999555, 0.007138, 0.999974],
    [0.000961, 1.000000, -0.391382, 0.999970, 0.000961, 1.000000],
    [0.000000, 1.000000, -0.516390, 1.000000, 0.000000, 1.000000],
];

/// How much of its full reach a corner has when half of a side is `room` radii long.
pub fn ease(room: f32) -> f32 {
    ((room - 1.0) / (REACH - 1.0)).clamp(0.0, 1.0)
}

/// Adds one corner, clockwise. `start` and `end` say how much it eases into the side it starts at and
/// into the one it ends at. Quadrants count from the lower right one.
pub fn add_corner(path: &mut Vec<Pos2>, center: Pos2, radius: f32, quadrant: u8, start: f32, end: f32) {
    if radius <= 0.0 {
        path.push(center);
        return;
    }
    let step = match radius {
        r if r <= 2.0 => 16,
        r if r < 12.0 => 4,
        r if r < 50.0 => 2,
        _ => 1,
    };
    let last = CURVES.len() - 1;
    let (circle, both) = ((1.0 - start) * (1.0 - end), start * end);
    let (first, second) = (start * (1.0 - end), end * (1.0 - start));
    path.extend((0..=last).step_by(step).map(|i| {
        let [cx, cy, bx, by, sx, sy] = CURVES[i];
        // Easing into the other side is the same curve in a mirror.
        let [.., ey, ex] = CURVES[last - i];
        let x = circle * cx + both * bx + first * sx + second * ex;
        let y = circle * cy + both * by + first * sy + second * ey;
        center
            + radius
                * match quadrant {
                    0 => vec2(x, y),
                    1 => vec2(-y, x),
                    2 => vec2(-x, -y),
                    _ => vec2(y, -x),
                }
    }));
}
