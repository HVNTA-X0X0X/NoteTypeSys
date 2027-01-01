//! Settings > Stylus > Stylus & AES 2.0 Calibration.
//!
//! One page to see what the pen is really sending and to set how the app reacts to it:
//!
//! * live telemetry: pressure at the digitizer's resolution, tilt, rotation, report rate and a
//!   lamp for every switch the pen can send, so a button that does nothing can be diagnosed;
//! * a test pad that draws with the real pressure curve;
//! * the pressure response curve, including a draggable custom Bezier;
//! * the two side buttons: which physical signal each reads (with "detect" learning), and what
//!   hold, click and double-click do;
//! * the eraser end, palm rejection mode and prediction.

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

use crate::engine::input::PressureCurve;
use crate::engine::pen::{
    ButtonSource, PalmMode, PenAction, PenPhase, PenPhysical, PressureResponse, pressure_levels,
};

use super::icons::{IconKind, paint_icon};
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{group, row, segmented, switch};

/// One stroke on the test pad, positions relative to the pad's top-left.
#[derive(Debug, Clone, Default)]
pub struct PadStroke {
    pub pts: Vec<(Vec2, f32)>,
}

#[derive(Debug, Default)]
pub struct CalibrationState {
    /// Which logical button (0 or 1) is waiting to learn its physical source.
    pub learning: Option<usize>,
    pub pad: Vec<PadStroke>,
    /// Bezier handle being dragged (0 or 1).
    pub dragging: Option<usize>,
    prev_physical: PenPhysical,
}

/// The first switch that went down between `prev` and `now`.
pub fn learn_source(prev: &PenPhysical, now: &PenPhysical) -> Option<ButtonSource> {
    ButtonSource::ALL
        .into_iter()
        .find(|s| s.pressed(now) && !s.pressed(prev))
}

/// Which Bezier handle (0 = first, 1 = second) is within `radius` of `pos` in a graph `rect`.
pub fn bezier_handle_at(b: [f32; 4], rect: Rect, pos: Pos2, radius: f32) -> Option<usize> {
    let to = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + x * rect.width(),
            rect.bottom() - y * rect.height(),
        )
    };
    [to(b[0], b[1]), to(b[2], b[3])]
        .into_iter()
        .enumerate()
        .map(|(i, h)| (i, h.distance(pos)))
        .filter(|(_, d)| *d <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Position in a graph rect as curve coordinates, clamped to 0..=1 on both axes.
pub fn graph_to_curve(rect: Rect, pos: Pos2) -> (f32, f32) {
    (
        ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
        ((rect.bottom() - pos.y) / rect.height()).clamp(0.0, 1.0),
    )
}

/// A human description of the digitizer's pressure resolution.
pub fn resolution_label(max: u32) -> String {
    match max {
        0 => crate::i18n::say("No native pen data yet. Touch the pen to the screen.").to_owned(),
        1024 => crate::i18n::say(
            "1024 levels (Windows-normalised; the device's own resolution is not exposed)",
        )
        .to_owned(),
        m if m >= 4000 => {
            crate::i18n::fill("{} levels (Wacom AES 2.0 class)", &[&(pressure_levels(m))])
        }
        m => crate::i18n::fill("{} levels", &[&(pressure_levels(m))]),
    }
}

pub fn action_icon(a: PenAction) -> IconKind {
    match a {
        PenAction::MomentaryStrokeEraser | PenAction::MomentaryPointEraser => IconKind::Eraser,
        PenAction::SmartLasso => IconKind::Lasso,
        PenAction::PanHand => IconKind::Hand,
        PenAction::ToggleLastTool => IconKind::Swap,
        PenAction::CycleFavoriteColors => IconKind::Palette,
        PenAction::QuickToolRadial => IconKind::Radial,
        PenAction::LaserPointer => IconKind::Laser,
        PenAction::Undo => IconKind::Undo,
        PenAction::Disabled => IconKind::Close,
    }
}

/// Collect pad strokes from this frame's pen points (or the pointer when no native pen is there).
fn feed_pad(ui: &Ui, app: &mut NoteSysApp, pad: Rect) {
    let hover_hit = |p: Pos2| pad.contains(p);
    if app.pen_input.session.native_seen {
        for p in app.pen_input.points.clone() {
            match p.phase {
                PenPhase::Down if hover_hit(p.pos) => app.pen_input.calib.pad.push(PadStroke {
                    pts: vec![(p.pos - pad.min, p.pressure)],
                }),
                PenPhase::Move if hover_hit(p.pos) => {
                    if let Some(s) = app.pen_input.calib.pad.last_mut() {
                        s.pts.push((p.pos - pad.min, p.pressure));
                    }
                }
                _ => {}
            }
        }
    } else {
        // Mouse fallback so the pad still works without a pen.
        let (down, pressed, pos) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.interact_pos(),
            )
        });
        if let Some(p) = pos
            && down
            && hover_hit(p)
        {
            if pressed {
                app.pen_input.calib.pad.push(PadStroke::default());
            }
            if let Some(s) = app.pen_input.calib.pad.last_mut() {
                s.pts.push((p - pad.min, 0.5));
            }
        }
    }
    if app.pen_input.calib.pad.len() > 60 {
        app.pen_input.calib.pad.remove(0);
    }
}

fn lamp(ui: &mut Ui, label: &str, on: bool) {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_primary());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(galley.size().x + 28.0, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        rect,
        12,
        if on {
            accent_color().gamma_multiply(0.18)
        } else {
            fill_soft()
        },
    );
    p.rect_stroke(
        rect,
        12,
        Stroke::new(
            1.0_f32,
            if on {
                accent_color()
            } else {
                Color32::TRANSPARENT
            },
        ),
        StrokeKind::Inside,
    );
    let row = crate::ui::dir::row(rect);
    p.circle_filled(
        row.pos(Pos2::new(rect.left() + 12.0, rect.center().y)),
        4.0,
        if on { accent_ink() } else { text_muted() },
    );
    row.galley(
        p,
        Pos2::new(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        if on { text_primary() } else { text_secondary() },
    );
}

fn action_combo(ui: &mut Ui, id: Id, current: &mut PenAction, momentary_only: bool) -> bool {
    let dd_id = id.with("apple_dd");
    let open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(dd_id))
        .unwrap_or(false);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(212.0, 30.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(8),
        if open {
            toolbar_active_pill()
        } else if resp.hovered() {
            fill_soft()
        } else {
            fill_control()
        },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(
            1.0_f32,
            if open {
                accent_color().gamma_multiply(0.55)
            } else {
                border_subtle()
            },
        ),
        StrokeKind::Inside,
    );
    let row = crate::ui::dir::row(rect);
    paint_icon(
        ui.painter(),
        row.rect(Rect::from_center_size(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Vec2::splat(16.0),
        )),
        action_icon(*current),
        accent_ink(),
    );
    let label_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 28.0, rect.top()),
        Pos2::new((rect.right() - 22.0).max(rect.left() + 28.0), rect.bottom()),
    );
    row.text(
        &ui.painter().with_clip_rect(row.rect(label_clip)),
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::say(current.label()),
        FontId::new(12.5, semibold_family()),
        text_primary(),
    );
    crate::ui::live_icons::paint(
        ui,
        resp.id,
        row.rect(Rect::from_center_size(
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Vec2::splat(11.0),
        )),
        if open { "chevron-up" } else { "chevron-down" },
        text_secondary(),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::ComboBox,
            ui.is_enabled(),
            crate::i18n::say(current.label()),
        )
    });
    let clicked = resp.clicked();
    if clicked {
        ui.ctx().data_mut(|d| d.insert_temp(dd_id, !open));
    }
    let mut changed = false;
    if open {
        let mut picked = false;
        let pop = egui::Area::new(dd_id.with("popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + Vec2::new(0.0, 5.0))
            .constrain_to(ui.ctx().content_rect().shrink(8.0))
            .show(ui.ctx(), |ui| {
                super::surfaces::frame(
                    ui,
                    14,
                    super::surfaces::Elevation::Popover,
                    egui::Margin::same(4),
                    |ui| {
                        ui.set_min_width(216.0);
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                let mut idx = 0usize;
                                for a in PenAction::ALL {
                                    if momentary_only
                                        && !(a.is_momentary() || a == PenAction::Disabled)
                                    {
                                        continue;
                                    }
                                    if super::widgets::menu_item(
                                        ui,
                                        idx == 0,
                                        Some(action_icon(a)),
                                        crate::i18n::say(a.label()),
                                        None,
                                        super::widgets::Trail::Check(*current == a),
                                    )
                                    .clicked()
                                    {
                                        if *current != a {
                                            *current = a;
                                            changed = true;
                                        }
                                        picked = true;
                                    }
                                    idx += 1;
                                }
                            });
                    },
                );
            });
        if picked
            || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
            || (pop.response.clicked_elsewhere() && !clicked)
        {
            ui.ctx().data_mut(|d| d.insert_temp(dd_id, false));
        }
    }
    changed
}

fn telemetry_card(ui: &mut Ui, app: &NoteSysApp) {
    let t = &app.pen_input.session.telemetry;
    let ph = t.physical;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        lamp(ui, crate::i18n::say("In range"), ph.in_range);
        lamp(ui, crate::i18n::say("Touching"), ph.in_contact);
        lamp(ui, crate::i18n::say("Barrel"), ph.barrel);
        lamp(ui, crate::i18n::say("Eraser switch"), ph.eraser_flag);
        lamp(ui, crate::i18n::say("Right-click"), ph.second_button);
        lamp(ui, crate::i18n::say("Middle-click"), ph.third_button);
        lamp(ui, crate::i18n::say("Eraser end"), ph.inverted);
    });
    ui.add_space(8.0);
    // Pressure bar.
    let max = t.pressure_max.max(1);
    let frac = t.pressure_raw as f32 / max as f32;
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(bar, 10, fill_control());
    if frac > 0.0 {
        p.rect_filled(
            Rect::from_min_size(
                bar.min,
                Vec2::new((bar.width() * frac).max(10.0), bar.height()),
            ),
            10,
            accent_color(),
        );
    }
    p.text(
        bar.center(),
        Align2::CENTER_CENTER,
        format!("{} / {}", t.pressure_raw, t.pressure_max),
        FontId::proportional(11.5),
        if frac > 0.5 {
            crate::ui::theme::on_accent()
        } else {
            text_primary()
        },
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(resolution_label(t.pressure_max))
            .size(11.5)
            .color(text_secondary()),
    );
    if t.max_seen > 0 {
        ui.label(
            RichText::new(crate::i18n::fill(
                "Highest level reached: {} of {}",
                &[&t.max_seen, &t.pressure_max],
            ))
            .size(11.5)
            .color(text_muted()),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        // Tilt dial: the dot is the pen's lean, the ring is 60 degrees.
        let (dial, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
        let p = ui.painter();
        p.circle_stroke(dial.center(), 30.0, Stroke::new(1.0_f32, border_subtle()));
        p.circle_stroke(
            dial.center(),
            15.0,
            Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
        );
        p.hline(
            dial.left() + 2.0..=dial.right() - 2.0,
            dial.center().y,
            Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
        );
        p.vline(
            dial.center().x,
            dial.top() + 2.0..=dial.bottom() - 2.0,
            Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
        );
        let k = 30.0 / crate::engine::pen::MAX_TILT_DEG;
        let dot = dial.center()
            + Vec2::new(t.tilt_deg[0], t.tilt_deg[1]).clamp(Vec2::splat(-60.0), Vec2::splat(60.0))
                * k;
        p.circle_filled(dot, 4.0, accent_color());
        ui.vertical(|ui| {
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Tilt  X {}°   Y {}°",
                    &[
                        &format_args!("{:+.0}", t.tilt_deg[0]),
                        &format_args!("{:+.0}", t.tilt_deg[1]),
                    ],
                ))
                .size(12.5),
            );
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Rotation  {}°",
                    &[&format_args!("{:.0}", t.rotation_deg)],
                ))
                .size(12.5),
            );
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Reports  {} Hz   ({} per frame)",
                    &[&format_args!("{:.0}", t.report_rate_hz()), &t.last_batch],
                ))
                .size(12.5),
            );
        });
    });
}

fn test_pad(ui: &mut Ui, app: &mut NoteSysApp) {
    let (pad, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 150.0), Sense::hover());
    feed_pad(ui, app, pad);
    let p = ui.painter().with_clip_rect(pad);
    super::preview::paint_preview_paper(&p, pad, crate::model::document::PaperTheme::White, 12);
    for s in &app.pen_input.calib.pad {
        for w in s.pts.windows(2) {
            let width = 0.8 + w[1].1 * 5.5;
            p.line_segment(
                [pad.min + w[0].0, pad.min + w[1].0],
                Stroke::new(width, crate::ui::theme::INK_DEFAULT),
            );
        }
        if s.pts.len() == 1 {
            p.circle_filled(
                pad.min + s.pts[0].0,
                1.5 + s.pts[0].1 * 3.0,
                crate::ui::theme::INK_DEFAULT,
            );
        }
    }
    // Hover reticle on the pad.
    if app.pen_input.session.in_range
        && !app.pen_input.session.in_contact
        && let Some(pos) = app.pen_input.session.pos
        && pad.contains(pos)
    {
        p.circle_stroke(pos, 6.0, Stroke::new(1.5_f32, accent_color()));
        p.circle_filled(pos, 1.5, accent_color());
    }
    if app.pen_input.calib.pad.is_empty() {
        p.text(
            pad.center(),
            Align2::CENTER_CENTER,
            crate::i18n::say("Write here to test pressure, tilt and your buttons"),
            FontId::proportional(12.5),
            Color32::from_gray(150),
        );
    }
}

fn curve_editor(ui: &mut Ui, app: &mut NoteSysApp) {
    let size = 176.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(rect, 12, fill_soft());
    for k in 1..4 {
        let f = k as f32 / 4.0;
        p.hline(
            rect.left()..=rect.right(),
            rect.bottom() - f * rect.height(),
            Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.5)),
        );
        p.vline(
            rect.left() + f * rect.width(),
            rect.top()..=rect.bottom(),
            Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.5)),
        );
    }
    let response = PressureResponse {
        curve: app.tools.pressure_curve,
        bezier: app.tools.pressure_bezier,
        enabled: app.tools.pressure_enabled,
    };
    let to = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + x * rect.width(),
            rect.bottom() - y * rect.height(),
        )
    };
    let pts: Vec<Pos2> = response
        .sample(48)
        .iter()
        .enumerate()
        .map(|(i, y)| to(i as f32 / 48.0, *y))
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, accent_color())));
    // Live position on the curve.
    let raw = crate::engine::pen::pressure_norm(
        app.pen_input.session.telemetry.pressure_raw,
        app.pen_input.session.telemetry.pressure_max.max(1),
    );
    if app.pen_input.session.in_contact || raw > 0.0 {
        p.circle_filled(to(raw, response.apply(raw)), 4.5, ACCENT_DANGER);
    }
    // Bezier handles when the curve is Custom.
    if app.tools.pressure_curve == PressureCurve::Custom && app.tools.pressure_enabled {
        let b = app.tools.pressure_bezier;
        for (a, h) in [
            (to(0.0, 0.0), to(b[0], b[1])),
            (to(1.0, 1.0), to(b[2], b[3])),
        ] {
            p.line_segment([a, h], Stroke::new(1.0_f32, text_muted()));
            p.circle_filled(h, 6.0, Color32::WHITE);
            p.circle_stroke(h, 6.0, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.drag_started()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            app.pen_input.calib.dragging = bezier_handle_at(b, rect, pos, 14.0);
        }
        if resp.dragged()
            && let (Some(i), Some(pos)) =
                (app.pen_input.calib.dragging, resp.interact_pointer_pos())
        {
            let (x, y) = graph_to_curve(rect, pos);
            app.tools.pressure_bezier[i * 2] = x;
            app.tools.pressure_bezier[i * 2 + 1] = y;
        }
        if resp.drag_stopped() {
            app.pen_input.calib.dragging = None;
        }
    }
}

pub fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    // Detect-learning: the next switch that goes down is assigned to the button being learned.
    if let Some(slot) = app.pen_input.calib.learning {
        let now = app.pen_input.session.telemetry.physical;
        if let Some(src) = learn_source(&app.pen_input.calib.prev_physical, &now) {
            let mut cfg = app.pen_input.session.cfg;
            cfg.barrel.sources[slot] = src;
            app.pen_input.session.set_config(cfg);
            app.pen_input.calib.learning = None;
        }
    }
    app.pen_input.calib.prev_physical = app.pen_input.session.telemetry.physical;
    if app.pen_input.session.in_range || app.pen_input.calib.learning.is_some() {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    group(ui, "The pen right now", "", |ui| {
        ui.add_space(8.0);
        telemetry_card(ui, app);
        ui.add_space(8.0);
    });

    group(
        ui,
        "Test pad",
        "Draws with your pressure curve. Hold a side button to test it.",
        |ui| {
            ui.add_space(8.0);
            test_pad(ui, app);
            ui.add_space(4.0);
            if super::widgets::action_button(ui, None, crate::i18n::say("Clear"), false).clicked() {
                app.pen_input.calib.pad.clear();
            }
            ui.add_space(8.0);
        },
    );

    group(
        ui,
        "Pressure response",
        "Soft reacts to a light touch, Firm needs more force. Custom lets you drag the curve.",
        |ui| {
            row(ui, true, crate::i18n::say("Curve"), |ui| {
                let mut c = app.tools.pressure_curve;
                if segmented(
                    ui,
                    &mut c,
                    &[
                        (PressureCurve::Soft, crate::i18n::say("Soft")),
                        (PressureCurve::Linear, crate::i18n::say("Linear")),
                        (PressureCurve::Firm, crate::i18n::say("Firm")),
                        (PressureCurve::Custom, crate::i18n::say("Custom")),
                    ],
                ) {
                    app.tools.pressure_curve = c;
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                curve_editor(ui, app);
                if app.tools.pressure_curve == PressureCurve::Custom
                    && super::widgets::action_button(
                        ui,
                        None,
                        crate::i18n::say("Reset curve"),
                        false,
                    )
                    .clicked()
                {
                    app.tools.pressure_bezier = crate::engine::pen::DEFAULT_BEZIER;
                }
            });
            ui.add_space(8.0);
            row(ui, false, crate::i18n::say("Shading when tilted"), |ui| {
                let slider =
                    super::widgets::LiquidSlider::new(&mut app.tools.tilt_sensitivity, 0.0..=1.0);
                ui.add(slider.show_value(false));
            });
        },
    );

    let mut cfg = app.pen_input.session.cfg;
    for (i, title) in [
        crate::i18n::say("Lower button"),
        crate::i18n::say("Upper button"),
    ]
    .into_iter()
    .enumerate()
    {
        group(
            ui,
            title,
            if i == 0 {
                crate::i18n::say("Hold works while touching or hovering.")
            } else {
                crate::i18n::say("A click opens the round palette. Held down, it draws a lasso.")
            },
            |ui| {
                row(ui, true, crate::i18n::say("Reads"), |ui| {
                    let learning = app.pen_input.calib.learning == Some(i);
                    let label = if learning {
                        crate::i18n::say("Press the button\u{2026}")
                    } else {
                        crate::i18n::say("Detect")
                    };
                    if super::widgets::action_button(ui, None, label, learning).clicked() {
                        app.pen_input.calib.learning = if learning { None } else { Some(i) };
                    }
                    let src_items: Vec<(ButtonSource, &str)> = ButtonSource::ALL
                        .iter()
                        .map(|&s| (s, crate::i18n::say(s.label())))
                        .collect();
                    super::widgets::dropdown_sized(
                        ui,
                        ("btn_src", i),
                        crate::i18n::say(cfg.barrel.sources[i].label()),
                        &mut cfg.barrel.sources[i],
                        &src_items,
                        160.0,
                    );
                });
                row(ui, false, crate::i18n::say("Press and hold"), |ui| {
                    action_combo(
                        ui,
                        Id::unique(("btn_hold", i)),
                        &mut cfg.barrel.buttons[i].hold,
                        true,
                    );
                });
                row(ui, false, crate::i18n::say("Click"), |ui| {
                    action_combo(
                        ui,
                        Id::unique(("btn_click", i)),
                        &mut cfg.barrel.buttons[i].click,
                        false,
                    );
                });
                row(ui, false, crate::i18n::say("Double-click"), |ui| {
                    action_combo(
                        ui,
                        Id::unique(("btn_dbl", i)),
                        &mut cfg.barrel.buttons[i].double,
                        false,
                    );
                });
            },
        );
    }
    group(ui, "Eraser end and timing", "", |ui| {
        row(ui, true, crate::i18n::say("Eraser end"), |ui| {
            action_combo(
                ui,
                Id::unique("eraser_end"),
                &mut cfg.barrel.eraser_end,
                true,
            );
        });
        row(
            ui,
            false,
            crate::i18n::say("Clicks only while hovering"),
            |ui| {
                switch(ui, &mut cfg.barrel.click_requires_hover);
            },
        );
        row(ui, false, crate::i18n::say("Hold delay"), |ui| {
            let mut v = cfg.barrel.hold_delay_ms as f32;
            if ui
                .add(
                    super::widgets::LiquidSlider::new(&mut v, 100.0..=600.0)
                        .suffix(" ms")
                        .fixed_decimals(0),
                )
                .changed()
            {
                cfg.barrel.hold_delay_ms = v as f64;
            }
        });
        row(ui, false, crate::i18n::say("Double-click window"), |ui| {
            let mut v = cfg.barrel.double_ms as f32;
            if ui
                .add(
                    super::widgets::LiquidSlider::new(&mut v, 150.0..=600.0)
                        .suffix(" ms")
                        .fixed_decimals(0),
                )
                .changed()
            {
                cfg.barrel.double_ms = v as f64;
            }
        });
    });
    group(
        ui,
        "Palm and ink",
        "Strict ignores a single finger beside a hovering pen but still allows a two-finger pinch.",
        |ui| {
            row(ui, true, crate::i18n::say("Touch while writing"), |ui| {
                segmented(
                    ui,
                    &mut cfg.palm,
                    &[
                        (PalmMode::Off, crate::i18n::say("Allow")),
                        (PalmMode::Contact, crate::i18n::say("Writing")),
                        (PalmMode::Strict, crate::i18n::say("Strict")),
                    ],
                );
            });
            row(ui, false, crate::i18n::say("Ink prediction"), |ui| {
                ui.add(
                    super::widgets::LiquidSlider::new(&mut cfg.predict_ms, 0.0..=16.0)
                        .suffix(" ms")
                        .fixed_decimals(0),
                );
            });
        },
    );
    if cfg != app.pen_input.session.cfg {
        // Strict and Contact modes also make fingers stop writing, as the older switch did.
        app.tools.strict_palm_rejection = cfg.palm != PalmMode::Off;
        app.pen_input.session.set_config(cfg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn learning_picks_the_first_newly_pressed_switch() {
        let none = PenPhysical {
            in_range: true,
            ..Default::default()
        };
        let barrel = PenPhysical {
            in_range: true,
            barrel: true,
            ..Default::default()
        };
        assert_eq!(learn_source(&none, &barrel), Some(ButtonSource::Barrel));
        // A switch that was already down is not "new".
        assert_eq!(learn_source(&barrel, &barrel), None);
        let right = PenPhysical {
            in_range: true,
            second_button: true,
            ..Default::default()
        };
        assert_eq!(
            learn_source(&none, &right),
            Some(ButtonSource::SecondButton)
        );
        let eraser = PenPhysical {
            in_range: true,
            barrel: true,
            eraser_flag: true,
            ..Default::default()
        };
        assert_eq!(
            learn_source(&barrel, &eraser),
            Some(ButtonSource::EraserFlag),
            "the newly added switch wins"
        );
        assert_eq!(learn_source(&none, &none), None);
    }

    #[test]
    fn bezier_handles_are_hit_by_distance_and_nearest_wins() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
        let b = [0.2, 0.8, 0.8, 0.2];
        // Handle 0 at (20, 20) screen, handle 1 at (80, 80).
        assert_eq!(bezier_handle_at(b, rect, pos2(21.0, 21.0), 10.0), Some(0));
        assert_eq!(bezier_handle_at(b, rect, pos2(79.0, 82.0), 10.0), Some(1));
        assert_eq!(bezier_handle_at(b, rect, pos2(50.0, 50.0), 10.0), None);
        // Overlapping handles: the closer one is chosen.
        let both = [0.5, 0.5, 0.52, 0.5];
        assert_eq!(
            bezier_handle_at(both, rect, pos2(52.0, 50.0), 10.0),
            Some(1)
        );
    }

    #[test]
    fn graph_coordinates_are_clamped_and_y_points_up() {
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 100.0));
        assert_eq!(
            graph_to_curve(rect, pos2(10.0, 110.0)),
            (0.0, 0.0),
            "bottom-left is the origin"
        );
        assert_eq!(graph_to_curve(rect, pos2(110.0, 10.0)), (1.0, 1.0));
        assert_eq!(graph_to_curve(rect, pos2(-50.0, 500.0)), (0.0, 0.0));
        assert_eq!(graph_to_curve(rect, pos2(60.0, 60.0)), (0.5, 0.5));
    }

    #[test]
    fn resolution_is_described_honestly() {
        assert!(resolution_label(0).contains("No native pen"));
        assert!(resolution_label(4095).contains("4096"));
        assert!(
            resolution_label(1024).contains("Windows-normalised"),
            "the 1024 fallback is not passed off as 4096"
        );
        assert_eq!(resolution_label(255), "256 levels");
    }

    #[test]
    fn every_action_has_an_icon_and_a_label() {
        for a in PenAction::ALL {
            assert!(!a.label().is_empty());
            let _ = action_icon(a);
        }
        assert_eq!(
            action_icon(PenAction::MomentaryStrokeEraser),
            IconKind::Eraser
        );
        assert_eq!(action_icon(PenAction::Disabled), IconKind::Close);
    }
}
