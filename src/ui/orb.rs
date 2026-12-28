//! The save indicator on a document tab: a small thinking orb while the notebook is being saved (and
//! sent to the cloud), then a green circle with a check mark when it is done.
//!
//! The orb is drawn from circles only (a glossy sphere with three soft blobs orbiting inside it and a
//! breathing glow), so it stays crisp at 16 pt and costs a handful of shapes per frame.

use egui::{Color32, Painter, Rect, Stroke, Vec2};

/// Blend `a` toward `b` by `t` (0 = a, 1 = b), keeping it opaque.
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The orb's three colours, all derived from the accent: a deep core, the accent, a light tint.
pub fn palette(accent: Color32) -> (Color32, Color32, Color32) {
    (
        blend(accent, Color32::BLACK, 0.82),
        accent,
        blend(accent, Color32::WHITE, 0.55),
    )
}

fn mul(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (c.a() as f32 * a.clamp(0.0, 1.0)) as u8,
    )
}

/// The thinking orb at `rect` (any size; designed for 16 pt), `t` in seconds.
pub fn paint_thinking(p: &Painter, rect: Rect, t: f32, accent: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    // Breathing glow outside the sphere.
    let breathe = 0.5 + 0.5 * (t * 2.4).sin();
    p.circle_filled(
        c,
        r * (1.0 + 0.10 * breathe),
        mul(accent, 0.18 + 0.12 * breathe),
    );
    // The sphere: dark core with a lighter lower rim.
    let (core, mid, light) = palette(accent);
    p.circle_filled(c, r * 0.86, core);
    // Three blobs orbit at different speeds and radii; each is a soft stack of circles.
    for (i, (speed, orbit, size)) in [
        (1.7_f32, 0.34_f32, 0.36_f32),
        (-2.3, 0.26, 0.30),
        (2.9, 0.40, 0.24),
    ]
    .into_iter()
    .enumerate()
    {
        let a = t * speed + i as f32 * 2.1;
        let pos = c + Vec2::new(a.cos(), a.sin()) * (r * orbit);
        for (k, (s, al)) in [(1.0_f32, 0.28_f32), (0.72, 0.42), (0.44, 0.7)]
            .into_iter()
            .enumerate()
        {
            let tint = if (i + k).is_multiple_of(2) {
                mid
            } else {
                light
            };
            p.circle_filled(pos, r * size * s, mul(tint, al));
        }
    }
    // Specular highlight and a thin rim.
    p.circle_filled(
        c + Vec2::new(-r * 0.30, -r * 0.34),
        r * 0.17,
        Color32::from_white_alpha(120),
    );
    p.circle_stroke(c, r * 0.86, Stroke::new(1.0_f32, mul(Color32::WHITE, 0.28)));
}

/// Whether a notification reports something that worked (it gets the green check).
pub fn is_success_message(msg: &str) -> bool {
    let m = crate::i18n::back(msg.trim_start()).to_lowercase();
    let failed = [
        "fail",
        "could not",
        "cannot",
        "can't",
        "error",
        "not found",
        "unable",
        "nothing",
    ]
    .iter()
    .any(|w| m.contains(w))
        || m.starts_with("no ")
        || m.contains(" not ")
        || m.contains('\u{2026}'); // "Reading..." is work in progress, not news
    !failed
        && (m.contains('\u{2713}')
            || [
                "saved",
                "connected",
                "copied",
                "exported",
                "imported",
                "synced",
                "done",
                "added",
                "restored",
                "found ",
            ]
            .iter()
            .any(|w| m.starts_with(w) || m.contains(&format!(" {w}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_good_news_gets_the_check() {
        for ok in [
            "Saved .notes archive",
            "Connected & saved to OneDrive \u{2713}",
            "Share link for Maths copied",
            "Exported PDF",
            "Found 3 line(s) of text; the page is now searchable",
        ] {
            assert!(is_success_message(ok), "{ok}");
        }
        for bad in [
            "Could not start winget: x",
            "OneDrive: 2 synced, 1 failed",
            "Text recognition failed: boom",
            "No printed text was found on this page",
            "Reading the text on this page\u{2026}",
        ] {
            assert!(!is_success_message(bad), "{bad}");
        }
    }
}
