//! What a screen shows while there is nothing on it yet: a small picture, one line that says what
//! belongs here, and one button that gets it there.

use egui::{
    Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Ui, Vec2, epaint::RectShape, pos2, vec2,
};

use super::icons::{IconKind, paint_icon};
use super::notesy::NotebroMood;
use super::theme::{accent_color, is_dark, semibold_family, text_primary, text_secondary};

#[derive(Clone, Copy)]
pub enum Picture {
    /// Sheets with a tile in front that carries this sign.
    Sheets(IconKind),
    /// Notebro in this mood, or the sheets if the mascot is switched off.
    Notebro(NotebroMood, IconKind),
}

impl From<IconKind> for Picture {
    fn from(icon: IconKind) -> Self {
        Self::Sheets(icon)
    }
}

/// Fills the width it is given. Returns whether the button was clicked.
pub fn show(
    ui: &mut Ui,
    picture: impl Into<Picture>,
    title: &str,
    text: &str,
    button: Option<&str>,
) -> bool {
    let narrow = ui.available_width() < 300.0;
    let (title, text) = (crate::i18n::say(title), crate::i18n::say(text));
    let grown = super::motion::enter_progress(ui.ctx(), Id::unique(("empty", title)));
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let gap = if narrow { 12.0 } else { 24.0 };
        ui.add_space(gap);
        let picture = match picture.into() {
            Picture::Notebro(_, icon) if !crate::appearance::show_notesy_mascot() => {
                Picture::Sheets(icon)
            }
            other => other,
        };
        match picture {
            Picture::Sheets(icon) => {
                let size = if narrow {
                    vec2(104.0, 78.0)
                } else {
                    vec2(144.0, 108.0)
                };
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                sheets(ui.painter(), rect, icon, grown);
            }
            Picture::Notebro(mood, _) => {
                let size = Vec2::splat(if narrow { 96.0 } else { 136.0 });
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                super::notesy::paint_notebro(ui.ctx(), ui.painter(), rect, mood, Vec2::splat(1.0));
            }
        }
        ui.add_space(if narrow { 10.0 } else { 16.0 });
        let line = |ui: &mut Ui, text: &str, font: FontId, color: Color32| {
            let wide = (ui.available_width() - 16.0).min(380.0);
            let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, wide);
            job.halign = egui::Align::Center;
            let galley = ui.painter().layout_job(job);
            ui.label(galley);
        };
        let size = if narrow { 13.5 } else { 17.0 };
        line(
            ui,
            title,
            FontId::new(size, semibold_family()),
            text_primary(),
        );
        if !text.is_empty() {
            ui.add_space(if narrow { 4.0 } else { 6.0 });
            let size = if narrow { 12.0 } else { 13.0 };
            line(ui, text, FontId::proportional(size), text_secondary());
        }
        if let Some(label) = button {
            ui.add_space(if narrow { 12.0 } else { 18.0 });
            clicked = super::widgets::action_button(ui, None, label, true).clicked();
        }
        ui.add_space(gap);
    });
    clicked
}

/// Two sheets that fan out behind a tile with the sign. Drawn for 144 × 108.
fn sheets(painter: &Painter, rect: Rect, icon: IconKind, open: f32) {
    let s = rect.width() / 144.0;
    let at = |x: f32, y: f32| rect.center() + vec2(x, y) * s;
    let (paper, line) = if is_dark() {
        (Color32::from_gray(58), Color32::from_white_alpha(38))
    } else {
        (Color32::WHITE, Color32::from_black_alpha(26))
    };
    let accent = accent_color();
    for (side, wide) in [(-1.0, [0.72, 0.5, 0.62]), (1.0, [0.6, 0.74, 0.44])] {
        let middle = at(side * 30.0 * open, -4.0);
        let turn = side * 0.2 * open;
        let sheet = Rect::from_center_size(middle, vec2(58.0, 76.0) * s);
        let part = |r: Rect, round: f32, color: Color32| {
            RectShape::filled(r, round * s, color).with_angle_and_pivot(turn, middle)
        };
        let shadow = part(
            sheet.translate(vec2(0.0, 4.0) * s),
            8.0,
            super::surfaces::SHADOW,
        );
        painter.add(shadow.with_blur_width(14.0 * s));
        painter.add(part(sheet, 8.0, paper));
        let bar = |row: f32, w: f32| {
            Rect::from_min_size(
                sheet.min + vec2(9.0, 11.0 + row * 9.0) * s,
                vec2(40.0 * w, 3.0) * s,
            )
        };
        painter.add(part(bar(0.0, 0.5), 1.5, accent.gamma_multiply(0.55)));
        for (row, w) in wide.into_iter().enumerate() {
            painter.add(part(bar(row as f32 + 1.0, w), 1.5, line));
        }
    }
    let side = 52.0 * s;
    let tile = Rect::from_center_size(at(0.0, 16.0), Vec2::splat(side));
    let round = CornerRadius::same((14.0 * s).round() as u8);
    let shadow = RectShape::filled(
        tile.translate(vec2(0.0, 5.0) * s),
        round,
        super::surfaces::SHADOW,
    );
    painter.add(shadow.with_blur_width(16.0 * s));
    painter.rect_filled(tile, round, accent);
    // Light from above.
    let edge = egui::Stroke::new(1.0_f32, Color32::from_white_alpha(56));
    painter.rect_stroke(tile, round, edge, egui::StrokeKind::Inside);
    let sign = Rect::from_center_size(tile.center(), Vec2::splat(26.0 * s));
    paint_icon(painter, sign, icon, crate::ui::theme::on_accent());
}

/// The same in the middle of `rect`, for screens that are painted by hand.
pub fn show_in(
    ui: &mut Ui,
    rect: Rect,
    picture: impl Into<Picture>,
    title: &str,
    text: &str,
    button: Option<&str>,
) -> bool {
    let high = 300.0_f32.min(rect.height());
    let place = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - high * 0.55),
        vec2(rect.width(), high),
    );
    let top: Pos2 = place.min.max(rect.min);
    let place = Rect::from_min_max(top, place.max);
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt("empty").max_rect(place));
    show(&mut child, picture, title, text, button)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_width_keeps_the_text_inside() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::theme::base_font_definitions());
        for wide in [180.0, 260.0, 900.0] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(wide, 700.0))),
                ..Default::default()
            };
            let mut used = Rect::NOTHING;
            let mut out = ctx.run_ui(raw, |ui| {
                let text = "Write “Question :: Answer” in any page and it becomes a card here.";
                show(
                    ui,
                    IconKind::Flashcards,
                    "No cards in this set yet",
                    text,
                    Some("Add a card"),
                );
                used = ui.min_rect();
            });
            out.textures_delta.clear();
            assert!(
                used.width() <= wide + 0.5 && used.height() < 420.0,
                "{wide}: {used:?}"
            );
        }
    }
}
