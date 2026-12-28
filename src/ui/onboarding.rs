//! An interactive tour that has the user try the real tools in a real notebook. Also the shared avatar painter used by the library header and the
//! account page.

use crate::ui::surfaces::OrGlass as _;
use egui::{Align2, Color32, FontId, Pos2, RichText, Sense, Stroke, Vec2};

use super::state::{ActiveTool, NoteSysApp};
use super::theme::{
    accent_color, accent_ink, is_dark, semibold_family, text_muted, text_primary, text_secondary,
};
use crate::model::account;

/// Username suggestion from a display name: lowercase letters and digits only.
pub fn suggest_username(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    s.chars().take(account::USERNAME_MAX).collect()
}

/// A picture as an egui texture, or `None` if it cannot be decoded.
pub fn texture_from_png(
    ctx: &egui::Context,
    name: &str,
    png: &[u8],
) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture(name, ci, egui::TextureOptions::LINEAR))
}

/// A round picture: the texture clipped to a circle (a textured triangle fan).
pub fn paint_circle_image(
    painter: &egui::Painter,
    center: Pos2,
    r: f32,
    tex: &egui::TextureHandle,
) {
    let n = 64;
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    let v = |p: Pos2, uv: Pos2| egui::epaint::Vertex {
        pos: p,
        uv,
        color: Color32::WHITE,
    };
    mesh.vertices.push(v(center, Pos2::new(0.5, 0.5)));
    for i in 0..=n {
        let a = std::f32::consts::TAU * i as f32 / n as f32;
        let (c, s) = (a.cos(), a.sin());
        mesh.vertices.push(v(
            Pos2::new(center.x + r * c, center.y + r * s),
            Pos2::new(0.5 + 0.5 * c, 0.5 + 0.5 * s),
        ));
    }
    for i in 0..n as u32 {
        mesh.indices.extend_from_slice(&[0, 1 + i, 2 + i]);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// BoardUI / NSM UI account avatar: circular image or monogram initial on accent with 1 px hairline ring.
pub fn paint_avatar(
    painter: &egui::Painter,
    center: Pos2,
    r: f32,
    tex: Option<&egui::TextureHandle>,
    initial: char,
) {
    match tex {
        Some(t) => paint_circle_image(painter, center, r, t),
        None => {
            painter.circle_filled(center, r, accent_color());
            painter.text(
                center,
                Align2::CENTER_CENTER,
                initial.to_string(),
                FontId::new(r * 0.95, semibold_family()),
                crate::ui::theme::on_accent(),
            );
        }
    }
    painter.circle_stroke(
        center,
        r,
        Stroke::new(
            1.0_f32,
            Color32::from_white_alpha(if is_dark() { 36 } else { 48 }),
        ),
    );
}

/// Load the saved picture into a texture once.
pub fn ensure_avatar(ctx: &egui::Context, app: &mut NoteSysApp) {
    if app.account_ui.avatar_checked || app.account_ui.account.is_none() {
        return;
    }
    app.account_ui.avatar_checked = true;
    if let Some(png) = account::load_avatar_from(&account::profile_dir()) {
        app.account_ui.avatar_tex = texture_from_png(ctx, "account-avatar", &png);
    }
}

fn finish_intro(app: &mut NoteSysApp) {
    if let Some(a) = &mut app.account_ui.account {
        a.intro_done = true;
        let _ = a.save();
    }
}

// ---- the interactive tour -------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    Write,
    Style,
    Highlight,
    Erase,
    Select,
    TypeText,
    Shape,
    AddPage,
    Sidebar,
    DarkMode,
}

const STEPS: [(Goal, &str, &str); 10] = [
    (
        Goal::Write,
        "Write something",
        "Pick the Pen (top bar) and write a word with your stylus, finger or mouse.",
    ),
    (
        Goal::Style,
        "Change the ink",
        "Tap another colour or thickness in the pen strip under the top bar.",
    ),
    (
        Goal::Highlight,
        "Highlight",
        "Choose the Highlighter, the marker icon next to the pen.",
    ),
    (
        Goal::Erase,
        "Erase",
        "Choose the Eraser and rub out part of your writing.",
    ),
    (
        Goal::Select,
        "Select and move",
        "Use the Lasso, or simply circle your writing with the pen. Then drag it to move it.",
    ),
    (
        Goal::TypeText,
        "Type text",
        "Choose the T tool, tap the page, type a sentence, then tap outside the box.",
    ),
    (
        Goal::Shape,
        "Draw a shape",
        "Choose Shapes and drag on the page. Try the flowchart shapes at the end of the strip.",
    ),
    (
        Goal::AddPage,
        "Add a page",
        "Tap the page+ button at the right of the top bar.",
    ),
    (
        Goal::Sidebar,
        "Browse your pages",
        "Tap the sidebar button at the far left to show page thumbnails and the outline.",
    ),
    (
        Goal::DarkMode,
        "Make it yours",
        "Tap the moon at the top right to switch to dark mode. Accent colours live in Settings.",
    ),
];

#[derive(Clone, Copy, Default)]
struct Base {
    strokes: usize,
    texts: usize,
    shapes: usize,
    pages: usize,
    color: usize,
    width: usize,
    theme: u8,
    sidebar: bool,
}

pub struct Tour {
    step: usize,
    base: Base,
}

fn counts(app: &NoteSysApp) -> Base {
    let mut b = Base {
        color: app.tools.pen_color_idx,
        width: app.tools.pen_width_idx,
        theme: app.tools.theme_mode,
        sidebar: app.split_ui.sidebar_open,
        ..Default::default()
    };
    if let Some(d) = app.active_doc() {
        let p = &d.notebook.pages;
        b.strokes = p.iter().map(|x| x.strokes.len()).sum();
        b.texts = p
            .iter()
            .map(|x| {
                x.text_boxes
                    .iter()
                    .filter(|t| !t.text.trim().is_empty())
                    .count()
            })
            .sum();
        b.shapes = p.iter().map(|x| x.shapes.len()).sum();
        b.pages = p.len();
    }
    b
}

fn reached(goal: Goal, app: &NoteSysApp, base: &Base) -> bool {
    let now = counts(app);
    match goal {
        Goal::Write => now.strokes > base.strokes,
        Goal::Style => now.color != base.color || now.width != base.width,
        Goal::Highlight => app.tools.active_tool == ActiveTool::Highlighter,
        Goal::Erase => {
            now.strokes < base.strokes
                || app.tools.active_tool == ActiveTool::Eraser && app.active_capture.is_some()
        }
        Goal::Select => app.active_doc().is_some_and(|d| !d.lasso.is_empty()),
        Goal::TypeText => now.texts > base.texts,
        Goal::Shape => now.shapes > base.shapes,
        Goal::AddPage => now.pages > base.pages,
        Goal::Sidebar => now.sidebar != base.sidebar,
        Goal::DarkMode => now.theme != base.theme,
    }
}

/// Open a fresh "Welcome" notebook and begin the tour in it.
pub fn start_tour(_ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::model::archive::NotebookAssets;
    use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};
    let mut nb = Notebook::new(
        crate::i18n::say("Welcome to NoteTypeSys"),
        None,
        CoverStyle::NoCover,
        PaperSize::A4,
        PaperTemplate::Dotted,
        PaperTheme::White,
    );
    let name = app
        .account_ui
        .account
        .as_ref()
        .map(|a| a.name.clone())
        .unwrap_or_default();
    if let Some(page) = nb.pages.first_mut() {
        page.text_boxes.push(crate::model::ink::TextBox {
            id: uuid::Uuid::new_v4(),
            x: 18.0,
            y: 18.0,
            width: 174.0,
            height: 30.0,
            text: crate::i18n::fill(
                "Welcome, {name}!\nThis page is yours to experiment on. Follow the tips below.",
                &[&name],
            ),
            font_size_pt: 16.0,
            color: crate::model::ink::RgbaColor::rgb(20, 22, 26),
            line_spacing: 1.2,
            ..Default::default()
        });
    }
    app.create_and_open_notebook(nb, NotebookAssets::default());
    app.split_ui.sidebar_open = false;
    app.tools.active_tool = ActiveTool::Pen;
    app.account_ui.tour = Some(Tour {
        step: 0,
        base: counts(app),
    });
}

/// The coach card at the bottom of the editor while the tour runs.
pub fn show_tour(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(tour) = &app.account_ui.tour else {
        return;
    };
    let (step, base) = (tour.step, tour.base);
    if app.screen != super::state::AppScreen::Workspace {
        return;
    }
    let (goal, title, body) = STEPS[step.min(STEPS.len() - 1)];
    let (title, body) = (crate::i18n::say(title), crate::i18n::say(body));
    let done = reached(goal, app, &base);
    let screen = ctx.content_rect();
    let mut advance = false;
    let mut end = false;
    egui::Area::new(egui::Id::unique("tour_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(Pos2::new(screen.center().x, screen.bottom() - 24.0))
        .pivot(Align2::CENTER_BOTTOM)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(if is_dark() {
                    crate::ui::theme::NEAR_BLACK
                } else {
                    Color32::WHITE
                })
                .corner_radius(20)
                .inner_margin(egui::Margin::symmetric(20, 16))
                .stroke(Stroke::new(
                    if done { 2.0_f32 } else { 0.0 },
                    crate::ui::theme::ACCENT_SUCCESS,
                ))
                .show_or_glass(ui, crate::ui::surfaces::Elevation::Sheet, |ui| {
                    ui.set_width(460.0_f32.min(screen.width() - 40.0));
                    ui.horizontal(|ui| {
                        for i in 0..STEPS.len() {
                            let (r, _) = ui.allocate_exact_size(
                                Vec2::new(if i == step { 22.0 } else { 8.0 }, 8.0),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                r,
                                4,
                                if i <= step {
                                    accent_ink()
                                } else {
                                    text_muted().gamma_multiply(0.4)
                                },
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "{} of {}",
                                    &[&(step + 1), &STEPS.len()],
                                ))
                                .size(13.0)
                                .color(text_muted()),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(if done {
                            format!("\u{2713} {title}")
                        } else {
                            title.to_string()
                        })
                        .size(20.0)
                        .family(semibold_family())
                        .color(if done {
                            crate::ui::theme::ACCENT_SUCCESS
                        } else {
                            text_primary()
                        }),
                    );
                    ui.label(RichText::new(body).size(15.0).color(text_secondary()));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(crate::i18n::say("End tour"))
                                        .size(14.0)
                                        .color(text_muted()),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            end = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let last = step + 1 >= STEPS.len();
                            let label = if done {
                                if last {
                                    crate::i18n::say("Finish")
                                } else {
                                    "Next"
                                }
                            } else {
                                crate::i18n::say("Skip step")
                            };
                            let btn =
                                egui::Button::new(RichText::new(label).size(15.0).color(if done {
                                    Color32::WHITE
                                } else {
                                    accent_color()
                                }))
                                .fill(if done {
                                    accent_color()
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(16)
                                .min_size(Vec2::new(96.0, 32.0));
                            if ui.add(btn).clicked() {
                                advance = true;
                            }
                        });
                    });
                });
        });
    // Moving on is automatic a moment after the goal is reached.
    if done {
        ctx.request_repaint_after(std::time::Duration::from_millis(900));
        let since: Option<f64> = ctx.data(|d| d.get_temp(egui::Id::unique("tour_done_at")));
        let now = ctx.input(|i| i.time);
        match since {
            None => ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique("tour_done_at"), now);
            }),
            Some(t) if now - t > 1.6 => advance = true,
            _ => {}
        }
    } else {
        ctx.data_mut(|d| d.remove::<f64>(egui::Id::unique("tour_done_at")));
    }
    if end {
        app.account_ui.tour = None;
        finish_intro(app);
        app.notify("Tour ended. Replay it any time from Settings > Account.");
    } else if advance {
        ctx.data_mut(|d| d.remove::<f64>(egui::Id::unique("tour_done_at")));
        if step + 1 >= STEPS.len() {
            app.account_ui.tour = None;
            finish_intro(app);
            app.notify("You're ready. Enjoy NoteTypeSys!");
        } else {
            let base = counts(app);
            app.account_ui.tour = Some(Tour {
                step: step + 1,
                base,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_are_suggested_from_the_name() {
        assert_eq!(suggest_username("Ada Lovelace"), "adalovelace");
        assert_eq!(
            suggest_username("  Zo\u{eb} O'Brien-Smith 3 "),
            "zoobriensmith3"
        );
        assert!(account::clean_username(&suggest_username("Ada Lovelace")).is_ok());
        assert_eq!(
            suggest_username(&"x".repeat(60)).len(),
            account::USERNAME_MAX
        );
        assert_eq!(suggest_username("\u{1f600}"), "");
    }

    #[test]
    fn every_tour_step_has_distinct_text() {
        let mut titles: Vec<&str> = STEPS.iter().map(|s| s.1).collect();
        titles.sort();
        titles.dedup();
        assert_eq!(titles.len(), STEPS.len());
        assert!(STEPS.iter().all(|s| !s.2.is_empty()));
    }
}
