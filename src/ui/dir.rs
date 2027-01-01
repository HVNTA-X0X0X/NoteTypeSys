//! Right-to-left languages: Arabic and Urdu see the sidebars, bars, rows and sheets as in a mirror.
//!
//! What is laid out by egui turns around by itself inside of [`mirror`]. What is painted at fixed
//! places goes through a [`Row`], which is told the places of a left-to-right language. In those
//! languages everything in here does nothing.

use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Ui};

use super::icons::IconKind;
use crate::i18n::is_rtl;

/// Mirrors everything in `ui`. Call it before anything is added.
pub fn mirror(ui: &mut Ui) {
    ui.mirror(is_rtl());
}

/// Something in a mirrored place that stays as it is: a page, a canvas, a calendar.
pub fn plain<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !ui.is_mirrored() {
        return add(ui);
    }
    ui.scope(|ui| {
        ui.mirror(false);
        add(ui)
    })
    .inner
}

/// The place of a row that is painted by hand.
#[derive(Clone, Copy)]
pub struct Row {
    place: Rect,
    turned: bool,
}

pub fn row(place: Rect) -> Row {
    Row {
        place,
        turned: is_rtl(),
    }
}

impl Row {
    pub fn x(self, x: f32) -> f32 {
        if self.turned {
            self.place.left() + self.place.right() - x
        } else {
            x
        }
    }

    pub fn pos(self, at: Pos2) -> Pos2 {
        Pos2::new(self.x(at.x), at.y)
    }

    pub fn rect(self, part: Rect) -> Rect {
        if !self.turned {
            return part;
        }
        Rect::from_x_y_ranges(self.x(part.right())..=self.x(part.left()), part.y_range())
    }

    /// As [`Painter::text`].
    pub fn text(
        self,
        p: &Painter,
        at: Pos2,
        anchor: Align2,
        text: impl ToString,
        font: FontId,
        color: Color32,
    ) -> Rect {
        p.text(self.pos(at), self.align(anchor), text, font, color)
    }

    /// As [`Painter::galley`], with `at` where its left top corner would be.
    pub fn galley(self, p: &Painter, at: Pos2, galley: std::sync::Arc<Galley>, color: Color32) {
        if !self.turned {
            p.galley(at, galley, color);
            return;
        }
        let at = self.rect(Rect::from_min_size(at, galley.size())).min;
        // A galley that is laid out from its right edge hangs to the left of its place.
        p.galley(at - galley.rect.min.to_vec2(), galley, color);
    }

    fn align(self, anchor: Align2) -> Align2 {
        let turn = |a| match a {
            egui::Align::Min => egui::Align::Max,
            egui::Align::Center => egui::Align::Center,
            egui::Align::Max => egui::Align::Min,
        };
        if self.turned {
            Align2([turn(anchor.x()), anchor.y()])
        } else {
            anchor
        }
    }
}

/// The side a line of text starts at.
pub fn start() -> Align2 {
    if is_rtl() {
        Align2::RIGHT_CENTER
    } else {
        Align2::LEFT_CENTER
    }
}

/// The side a row ends at.
pub fn end() -> Align2 {
    if is_rtl() {
        Align2::LEFT_CENTER
    } else {
        Align2::RIGHT_CENTER
    }
}

/// The arrow that leads on: to the right, or to the left where reading goes that way.
pub fn onward() -> &'static str {
    onward_icon().slug()
}

pub fn onward_icon() -> IconKind {
    if is_rtl() {
        IconKind::ChevronLeft
    } else {
        IconKind::ChevronRight
    }
}

/// Puts a menu below its button, `gap` lower. They share the edge where reading starts.
pub fn below(area: egui::Area, button: Rect, gap: f32) -> egui::Area {
    let down = egui::vec2(0.0, gap);
    if is_rtl() {
        area.pivot(Align2::RIGHT_TOP)
            .fixed_pos(button.right_bottom() + down)
    } else {
        area.fixed_pos(button.left_bottom() + down)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Layout, pos2, vec2};

    /// Two buttons in a row and one at its end, as (left, right, end), then a line of text's place.
    fn row_of_three(turned: bool) -> [Rect; 4] {
        let ctx = egui::Context::default();
        let mut out = [Rect::NOTHING; 4];
        let mut done = ctx.run_ui(egui::RawInput::default(), |ui| {
            let area = Rect::from_min_size(pos2(100.0, 50.0), vec2(300.0, 200.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
            ui.mirror(turned);
            let put = |ui: &mut Ui| ui.allocate_space(vec2(20.0, 20.0)).1;
            ui.horizontal(|ui| {
                out[0] = put(ui);
                out[1] = put(ui);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.horizontal(|ui| out[2] = put(ui));
                });
            });
            ui.vertical(|ui| out[3] = put(ui));
        });
        done.textures_delta.clear();
        out
    }

    #[test]
    fn a_mirrored_row_is_the_mirror_image() {
        let (usual, turned) = (row_of_three(false), row_of_three(true));
        assert!(usual[0].left() < usual[1].left() && usual[1].left() < usual[2].left());
        for (a, b) in usual.iter().zip(&turned) {
            let mirror = 100.0 + 400.0 - a.right();
            assert!((mirror - b.left()).abs() < 0.6, "{a:?} {b:?}");
            assert_eq!(a.y_range(), b.y_range());
        }
    }

    #[test]
    fn painted_rows_turn_only_when_asked() {
        let place = Rect::from_min_size(pos2(10.0, 0.0), vec2(100.0, 30.0));
        let icon = Rect::from_min_size(pos2(15.0, 5.0), vec2(20.0, 20.0));
        let row = |turned| Row { place, turned };
        assert_eq!(row(false).rect(icon), icon);
        assert_eq!(
            row(true).rect(icon).x_range(),
            egui::Rangef::new(85.0, 105.0)
        );
        assert_eq!(row(true).align(Align2::LEFT_TOP), Align2::RIGHT_TOP);
        assert_eq!(row(false).align(Align2::LEFT_TOP), Align2::LEFT_TOP);
    }
}
