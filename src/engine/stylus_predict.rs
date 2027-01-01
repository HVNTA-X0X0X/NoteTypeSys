//! Kinematic / Constant-Acceleration Kalman Stylus Predictor (1–2 Frame Ahead Speculative Nib).
//!
//! Estimates smoothed 2D position, velocity, and damped acceleration from the trailing window of
//! `StrokeSample`s so live ink stays glued directly under the stylus tip at 60–120 Hz.

use crate::model::ink::StrokeSample;

/// Predict the next `(x, y)` stylus nib position `horizon_ms` milliseconds ahead (typically 8–16 ms).
/// Returns `None` when fewer than 3 samples exist or motion is stationary.
pub fn predict_next_sample(samples: &[StrokeSample], horizon_ms: f32) -> Option<StrokeSample> {
    let n = samples.len();
    if n < 3 {
        return None;
    }
    let s0 = samples[n - 3];
    let s1 = samples[n - 2];
    let s2 = samples[n - 1];

    let dt1 = (s1.timestamp_ms.saturating_sub(s0.timestamp_ms).max(2) as f32) * 0.001;
    let dt2 = (s2.timestamp_ms.saturating_sub(s1.timestamp_ms).max(2) as f32) * 0.001;
    let h = (horizon_ms.clamp(2.0, 24.0)) * 0.001;

    let vx1 = (s1.x - s0.x) / dt1;
    let vy1 = (s1.y - s0.y) / dt1;
    let vx2 = (s2.x - s1.x) / dt2;
    let vy2 = (s2.y - s1.y) / dt2;

    // Alpha-beta-gamma smoothed velocity & damped acceleration to avoid overshoot on sharp corners.
    let vx = 0.35 * vx1 + 0.65 * vx2;
    let vy = 0.35 * vy1 + 0.65 * vy2;
    let speed = vx.hypot(vy);
    if speed < 1.5 {
        return None;
    }
    let ax = ((vx2 - vx1) / (0.5 * (dt1 + dt2))).clamp(-1200.0, 1200.0) * 0.35;
    let ay = ((vy2 - vy1) / (0.5 * (dt1 + dt2))).clamp(-1200.0, 1200.0) * 0.35;

    let mut dx = vx * h + 0.5 * ax * h * h;
    let mut dy = vy * h + 0.5 * ay * h * h;

    // Clamp speculative reach to <= 4.5 mm so sudden stops never create visible tails.
    let step = dx.hypot(dy);
    if step > 4.5 {
        let k = 4.5 / step;
        dx *= k;
        dy *= k;
    }

    Some(StrokeSample {
        x: s2.x + dx,
        y: s2.y + dy,
        pressure: s2.pressure,
        tilt_x: s2.tilt_x,
        tilt_y: s2.tilt_y,
        timestamp_ms: s2.timestamp_ms.saturating_add(horizon_ms.round() as u64),
        twist: s2.twist,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicts_forward_along_stylus_trajectory() {
        let s = vec![
            StrokeSample {
                x: 10.0,
                y: 10.0,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: 0,
                twist: 0.0,
            },
            StrokeSample {
                x: 12.0,
                y: 10.0,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: 8,
                twist: 0.0,
            },
            StrokeSample {
                x: 14.0,
                y: 10.0,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: 16,
                twist: 0.0,
            },
        ];
        let p = predict_next_sample(&s, 8.0).unwrap();
        assert!(p.x > 15.5 && p.x < 17.0);
        assert!((p.y - 10.0).abs() < 0.05);
    }
}
