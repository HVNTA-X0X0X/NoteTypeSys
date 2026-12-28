//! Dynamic floating tool pill property strips.

use super::pill_label;
use crate::engine::eraser::EraserMode;
use crate::model::ink::PenTool;
use crate::model::ink::RgbaColor;
use crate::model::ink::ShapeKind;
use crate::model::ink::TextBox;
use crate::ui::floating::BUTTON;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::icons::paint_icon;
use crate::ui::spoken::Tip as _;
use crate::ui::state::LaserMode;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use egui::Color32;
use egui::CornerRadius;
use egui::Pos2;
use egui::Rect;
use egui::RichText;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use uuid::Uuid;

/// The Procreate pen: pick one of the imported brushes from a drop-down that shows how each one
/// draws, import more, remove one, or open the folder they live in. The pen's own thickness,
/// opacity, pressure, tilt and stabilisation settings (below) apply to the chosen brush.
pub(super) fn procreate_group(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::ui::preview::{brush_thumb, paint_brush_thumb};
    crate::ui::widgets::group(ui, "PROCREATE BRUSH", "", |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(4.0);
        let imported = crate::model::brushes::list();
        if imported.is_empty() {
            ui.label(RichText::new(crate::i18n::say("No Procreate brushes yet. Import a .brush or .brushset file and it appears here.")).size(12.0).color(text_muted()));
        } else {
            let current = app
                .tools
                .procreate_brush
                .filter(|id| imported.iter().any(|(i, _)| i == id))
                .or_else(|| imported.first().map(|(i, _)| *i));
            if app.tools.procreate_brush != current {
                app.tools.procreate_brush = current;
            }
            let name = current
                .and_then(|id| {
                    imported
                        .iter()
                        .find(|(i, _)| *i == id)
                        .map(|(_, n)| n.clone())
                })
                .unwrap_or_default();
            // How the chosen brush looks.
            let (card, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::hover());
            let thumb = current.and_then(|id| brush_thumb(ui.ctx(), id));
            paint_brush_thumb(ui.painter(), card, thumb.as_ref(), false);
            let mut pick: Option<Uuid> = None;
            // The drop-down is drawn inline: the pen popover sits above ordinary pop-ups, so a
            // floating combo list would open underneath it.
            let open_id = egui::Id::unique("procreate_list_open");
            let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
            let head = ui.add_sized(
                [ui.available_width() - 8.0, 30.0],
                egui::Button::new(RichText::new(name).size(13.0)),
            );
            crate::ui::live_icons::paint(
                ui,
                head.id,
                Rect::from_center_size(
                    Pos2::new(head.rect.right() - 16.0, head.rect.center().y),
                    Vec2::splat(14.0),
                ),
                if open { "chevron-up" } else { "chevron-down" },
                text_secondary(),
            );
            if head.clicked() {
                open = !open;
            }
            if open {
                egui::ScrollArea::vertical()
                    .id_salt("procreate_list")
                    .max_height(250.0)
                    .show(ui, |ui| {
                        for (id, nm) in &imported {
                            let (row, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 60.0),
                                Sense::click(),
                            );
                            let sel = current == Some(*id);
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    row,
                                    8,
                                    ui.visuals().widgets.hovered.bg_fill,
                                );
                            }
                            let cardr = Rect::from_min_size(
                                row.min + Vec2::new(2.0, 3.0),
                                Vec2::new(row.width() * 0.42, row.height() - 6.0),
                            );
                            paint_brush_thumb(
                                ui.painter(),
                                cardr,
                                brush_thumb(ui.ctx(), *id).as_ref(),
                                sel,
                            );
                            ui.painter().with_clip_rect(row).text(
                                Pos2::new(cardr.right() + 8.0, row.center().y),
                                egui::Align2::LEFT_CENTER,
                                nm,
                                egui::FontId::proportional(12.5),
                                if sel { accent_ink() } else { text_primary() },
                            );
                            if resp.clicked() {
                                pick = Some(*id);
                                open = false;
                            }
                        }
                    });
            }
            ui.data_mut(|d| d.insert_temp(open_id, open));
            if let Some(id) = pick {
                app.tools.procreate_brush = Some(id);
            }
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::say("Import\u{2026}")).clicked()
                && let Some(paths) = rfd::FileDialog::new()
                    .add_filter(
                        crate::i18n::say("Procreate brushes"),
                        &["brush", "brushset"],
                    )
                    .pick_files()
            {
                for p in paths {
                    app.import_brush_file(&p);
                }
            }
            if let Some(id) = app.tools.procreate_brush
                && imported.iter().any(|(i, _)| *i == id)
                && ui
                    .button(crate::i18n::say("Remove"))
                    .tip("Remove this brush from the library")
                    .clicked()
            {
                crate::model::brushes::remove_from_library(id);
                app.tools.procreate_brush = None;
            }
            if ui.button(crate::i18n::say("Open folder")).clicked() {
                crate::ui::settings::open_folder(&crate::model::brushes::brushes_dir());
            }
        });
        ui.label(
            RichText::new(crate::i18n::fill(
                "Stored in {}",
                &[&(crate::model::brushes::brushes_dir().display())],
            ))
            .size(11.0)
            .color(text_muted()),
        );
        ui.add_space(2.0);
    });
}

pub(super) const PEN_CHOICES: [(PenTool, IconKind, &str, &str); 7] = [
    (
        PenTool::FountainPen,
        IconKind::FountainNib,
        "Fountain pen",
        "Split-tine nib with ink flow & shading",
    ),
    (
        PenTool::BallpointPen,
        IconKind::BallpointNib,
        "Ballpoint pen",
        "Crisp oil-paste density & uniform width",
    ),
    (
        PenTool::BrushPen,
        IconKind::BrushNib,
        "Brush pen",
        "Elastic bristle flex & tapered tails",
    ),
    (
        PenTool::Pencil,
        IconKind::PencilNib,
        "Pencil & Media",
        "HB, 6B, Coloured, Crayon & Watercolour",
    ),
    (
        PenTool::Fineliner,
        IconKind::FinelinerNib,
        "Fineliner",
        "Calibrated constant-width drafting nib",
    ),
    (
        PenTool::Calligraphy,
        IconKind::CalligraphyNib,
        "Calligraphy pen",
        "True angled broad-edge chisel nib",
    ),
    (
        PenTool::Pencil,
        IconKind::ProcreateNib,
        "Imported brush",
        "Uses a brush from your Procreate library",
    ),
];

/// Formats `total_secs` into `MM:SS` on a stack buffer with zero heap allocations.
pub(super) fn format_mm_ss_inline(total_secs: u64, buf: &mut [u8; 8]) -> &str {
    let mins = (total_secs / 60).min(999);
    let secs = total_secs % 60;
    let len = if mins >= 100 {
        buf[0] = b'0' + ((mins / 100) % 10) as u8;
        buf[1] = b'0' + ((mins / 10) % 10) as u8;
        buf[2] = b'0' + (mins % 10) as u8;
        buf[3] = b':';
        buf[4] = b'0' + (secs / 10) as u8;
        buf[5] = b'0' + (secs % 10) as u8;
        6
    } else {
        buf[0] = b'0' + (mins / 10) as u8;
        buf[1] = b'0' + (mins % 10) as u8;
        buf[2] = b':';
        buf[3] = b'0' + (secs / 10) as u8;
        buf[4] = b'0' + (secs % 10) as u8;
        5
    };
    std::str::from_utf8(&buf[..len]).unwrap_or("00:00")
}

/// Crisp divider inside the floating tool capsule: horizontal hairline when docked Left/Right,
/// vertical separator when docked Top/Bottom.
#[inline]
pub(super) fn pill_divider(ui: &mut Ui, vertical: bool) {
    if vertical {
        let (r, _) = ui.allocate_exact_size(Vec2::new(28.0, 6.0), Sense::hover());
        ui.painter().hline(
            egui::Rangef::new(r.left() + 4.0, r.right() - 4.0),
            r.center().y,
            Stroke::new(1.0_f32, border_subtle()),
        );
    } else {
        ui.separator();
    }
}

/// Compact vertical GoodNotes-style Pen capsule strip (~36 px wide).
pub(super) fn show_pen_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    let active_index = PEN_CHOICES
        .iter()
        .position(|&(profile, icon, _, _)| {
            app.tools.pen_profile == profile
                && (profile != PenTool::Pencil
                    || app.tools.procreate_pen == (icon == IconKind::ProcreateNib))
        })
        .unwrap_or(0);
    let (_, active_icon, active_label, _) = PEN_CHOICES[active_index];
    let active_label = crate::i18n::say(active_label);

    let (nib_r, nib_resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    if nib_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(
        nib_r,
        control_radius(12),
        if app.tools.show_pen_popover {
            accent_color()
        } else {
            toolbar_active_pill()
        },
    );
    paint_icon(
        ui.painter(),
        Rect::from_center_size(nib_r.center() + Vec2::new(-1.0, 0.0), Vec2::splat(22.0)),
        active_icon,
        if app.tools.show_pen_popover {
            Color32::WHITE
        } else {
            accent_ink()
        },
    );
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            Pos2::new(nib_r.right() - 6.0, nib_r.bottom() - 6.0),
            Vec2::splat(8.0),
        ),
        IconKind::ChevronDown,
        if app.tools.show_pen_popover {
            Color32::WHITE
        } else {
            text_secondary()
        },
    );
    if nib_resp
        .tip(crate::i18n::fill(
            "{active_label} — click for styles & settings",
            &[&active_label],
        ))
        .clicked()
    {
        app.tools.show_pen_popover = !app.tools.show_pen_popover;
    }

    let slot_lbl = if app.active_pen_slot == 0 { "P1" } else { "P2" };
    let (sl_r, sl_resp) = ui.allocate_exact_size(Vec2::new(32.0, 22.0), Sense::click());
    if sl_resp.hovered() {
        ui.painter()
            .rect_filled(sl_r, control_radius(8), fill_soft());
    }
    ui.painter().text(
        sl_r.center(),
        egui::Align2::CENTER_CENTER,
        slot_lbl,
        egui::FontId::new(11.0, semibold_family()),
        accent_ink(),
    );
    if sl_resp.tip("Toggle Pen 1 / Pen 2 preset").clicked() {
        app.switch_pen_slot(1 - app.active_pen_slot);
    }

    pill_divider(ui, true);

    for i in 0..3 {
        let mm = app.tools.pen_widths_mm[i];
        let active = app.tools.pen_width_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::new(32.0, 26.0), Sense::click());
        if active {
            ui.painter()
                .rect_filled(r, control_radius(8), toolbar_active_pill());
        } else if resp.hovered() {
            ui.painter().rect_filled(r, control_radius(8), fill_soft());
        }
        let thick = (mm * 2.8).clamp(1.4, 5.5);
        ui.painter().line_segment(
            [
                Pos2::new(r.left() + 6.0, r.center().y),
                Pos2::new(r.right() - 6.0, r.center().y),
            ],
            Stroke::new(
                thick,
                if active {
                    accent_ink()
                } else {
                    text_secondary()
                },
            ),
        );
        if resp
            .on_hover_ui(|ui| {
                ui.label(crate::i18n::fill("{mm} mm", &[&format_args!("{:.2}", mm)]));
            })
            .clicked()
        {
            app.tools.pen_width_idx = i;
        }
    }

    pill_divider(ui, true);

    for i in 0..app.tools.pen_colors.len() {
        let c = app.tools.pen_colors[i].to_egui();
        let active = app.tools.pen_color_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
        ui.painter().circle_filled(r.center(), 10.0, c);
        if active {
            ui.painter()
                .circle_stroke(r.center(), 12.5, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            if active {
                app.tools.show_color_popover = !app.tools.show_color_popover;
                app.tools.hex_input = app.tools.pen_colors[i].to_hex();
            } else {
                app.tools.pen_color_idx = i;
            }
        }
    }

    if dark_icon_button(
        ui,
        IconKind::Plus,
        false,
        crate::i18n::say("Color Wheel & Hex Input"),
        32.0,
    )
    .clicked()
    {
        app.tools.show_color_popover = !app.tools.show_color_popover;
        app.tools.hex_input = app.tools.active_pen_color().to_hex();
    }
}

/// Compact vertical GoodNotes-style Highlighter capsule strip (~36 px wide).
pub(super) fn show_highlighter_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    if dark_icon_button(
        ui,
        IconKind::Ruler,
        app.tools.hl_straight_line,
        if app.tools.hl_straight_line {
            crate::i18n::say("Straight Line: ON")
        } else {
            crate::i18n::say("Straight Line: OFF")
        },
        32.0,
    )
    .clicked()
    {
        app.tools.hl_straight_line = !app.tools.hl_straight_line;
    }
    pill_divider(ui, true);
    for i in 0..3 {
        let mm = app.tools.hl_widths_mm[i];
        let active = app.tools.hl_width_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::new(32.0, 26.0), Sense::click());
        if active {
            ui.painter()
                .rect_filled(r, control_radius(8), toolbar_active_pill());
        } else if resp.hovered() {
            ui.painter().rect_filled(r, control_radius(8), fill_soft());
        }
        let thick = (mm * 0.95).clamp(2.2, 7.5);
        ui.painter().line_segment(
            [
                Pos2::new(r.left() + 6.0, r.center().y),
                Pos2::new(r.right() - 6.0, r.center().y),
            ],
            Stroke::new(
                thick,
                if active {
                    accent_ink()
                } else {
                    text_secondary()
                },
            ),
        );
        if resp
            .on_hover_ui(|ui| {
                ui.label(crate::i18n::fill("{mm} mm", &[&format_args!("{:.1}", mm)]));
            })
            .clicked()
        {
            app.tools.hl_width_idx = i;
        }
    }
    pill_divider(ui, true);
    for i in 0..app.tools.hl_colors.len() {
        let c = app.tools.hl_colors[i].with_alpha(235).to_egui();
        let active = app.tools.hl_color_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
        ui.painter().circle_filled(r.center(), 10.0, c);
        if active {
            ui.painter()
                .circle_stroke(r.center(), 12.5, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            app.tools.hl_color_idx = i;
        }
    }
    if dark_icon_button(
        ui,
        IconKind::Plus,
        false,
        crate::i18n::say("Custom Highlighter Color"),
        32.0,
    )
    .clicked()
    {
        app.tools.show_color_popover = !app.tools.show_color_popover;
    }
    if dark_icon_button(
        ui,
        IconKind::ChevronDown,
        app.tools.show_pen_popover,
        crate::i18n::say("Settings and live preview"),
        32.0,
    )
    .clicked()
    {
        app.tools.show_pen_popover = !app.tools.show_pen_popover;
    }
}

/// Compact vertical GoodNotes-style Eraser capsule strip (~36 px wide).
pub(super) fn show_eraser_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    if dark_icon_button(
        ui,
        IconKind::Eraser,
        app.tools.show_pen_popover,
        &crate::i18n::fill(
            "Eraser ({}) — click for mode & auto-deselect",
            &[&crate::i18n::say(app.tools.eraser_mode.label())],
        ),
        32.0,
    )
    .clicked()
    {
        app.tools.show_pen_popover = !app.tools.show_pen_popover;
    }
    pill_divider(ui, true);
    for (i, rad) in [(0usize, 5.0f32), (1, 7.5), (2, 10.0)] {
        let active = app.tools.eraser_size_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
        ui.painter().circle_filled(r.center(), rad, fill_control());
        ui.painter().circle_stroke(
            r.center(),
            rad,
            Stroke::new(
                2.0_f32,
                if active {
                    accent_ink()
                } else {
                    text_secondary()
                },
            ),
        );
        let eraser_mm = app.tools.eraser_sizes_mm[i];
        if resp
            .on_hover_ui(|ui| {
                ui.label(crate::i18n::fill(
                    "{eraser_mm} mm",
                    &[&format_args!("{:.1}", eraser_mm)],
                ));
            })
            .clicked()
        {
            app.tools.eraser_size_idx = i;
        }
    }
}

/// Compact vertical Tape capsule strip (~36 px wide).
pub(super) fn show_tape_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    if dark_icon_button(
        ui,
        IconKind::Ruler,
        app.tools.tape_straight,
        crate::i18n::say("Straight Tape"),
        32.0,
    )
    .clicked()
    {
        app.tools.tape_straight = !app.tools.tape_straight;
    }
    pill_divider(ui, true);
    for c in [
        RgbaColor::rgb(245, 212, 92),
        RgbaColor::rgb(135, 198, 250),
        RgbaColor::rgb(154, 230, 178),
        RgbaColor::rgb(248, 168, 188),
        RgbaColor::rgb(82, 86, 98),
    ] {
        let active = app.tools.tape_color == c;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
        ui.painter().circle_filled(r.center(), 10.0, c.to_egui());
        if active {
            ui.painter()
                .circle_stroke(r.center(), 12.5, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            app.tools.tape_color = c;
        }
    }
    pill_divider(ui, true);
    if dark_icon_button(
        ui,
        IconKind::Tape,
        false,
        crate::i18n::say("Toggle Hide / Reveal All Tape"),
        32.0,
    )
    .clicked()
        && let Some(doc) = app.active_doc_mut()
    {
        let p = doc.active_page;
        if let Some(page) = doc.notebook.pages.get_mut(p) {
            let any_hidden = page.tape_strips.iter().any(|s| !s.revealed);
            for s in &mut page.tape_strips {
                s.revealed = any_hidden;
            }
            doc.dirty = true;
        }
    }
    if dark_icon_button(
        ui,
        IconKind::Trash,
        false,
        crate::i18n::say("Remove All Tape on Page"),
        32.0,
    )
    .clicked()
        && let Some(doc) = app.active_doc_mut()
    {
        let p = doc.active_page;
        doc.push_undo_snapshot(p);
        if let Some(page) = doc.notebook.pages.get_mut(p) {
            page.tape_strips.clear();
        }
    }
}

/// Compact vertical Shapes capsule strip (~36 px wide).
pub(super) fn show_shapes_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    let kinds = [
        ShapeKind::Line,
        ShapeKind::Arrow,
        ShapeKind::DoubleArrow,
        ShapeKind::Rectangle,
        ShapeKind::CloudedRectangle,
        ShapeKind::Circle,
        ShapeKind::Ellipse,
        ShapeKind::Triangle,
        ShapeKind::Pentagon,
        ShapeKind::Hexagon,
        ShapeKind::Polyline,
        ShapeKind::Spline,
        ShapeKind::Arc,
        ShapeKind::CalloutBox,
        ShapeKind::SpeechBubble,
        ShapeKind::Diamond,
        ShapeKind::Parallelogram,
        ShapeKind::Terminator,
        ShapeKind::Connector,
    ];
    let mut kind = app.tools.shape_kind;
    if crate::ui::preview::shape_picker_popup(ui, &mut kind, app.tools.shape_fill, &kinds) {
        app.tools.shape_kind = kind;
    }
    pill_divider(ui, true);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    if app.tools.shape_fill {
        ui.painter()
            .rect_filled(rect, control_radius(8), toolbar_active_pill());
    }
    let ink = if app.tools.shape_fill {
        accent_ink()
    } else {
        icon_fg()
    };
    let c = RgbaColor {
        r: ink.r(),
        g: ink.g(),
        b: ink.b(),
        a: 255,
    };
    crate::ui::preview::paint_shape_swatch(
        ui.painter(),
        rect.shrink(6.0),
        app.tools.shape_kind,
        c,
        app.tools.shape_fill.then_some(RgbaColor { a: 150, ..c }),
    );
    if resp
        .tip(if app.tools.shape_fill {
            crate::i18n::say("Filled")
        } else {
            crate::i18n::say("Outline only")
        })
        .clicked()
    {
        app.tools.shape_fill = !app.tools.shape_fill;
    }
    if dark_icon_button(
        ui,
        IconKind::Grid,
        false,
        crate::i18n::say("Insert coordinate system"),
        32.0,
    )
    .clicked()
    {
        insert_coordinate_system(app);
    }
}

/// Compact vertical Laser capsule strip (~36 px wide).
pub(super) fn show_laser_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    let is_ribbon = app.tools.laser_mode == LaserMode::Ribbon;
    if dark_icon_button(
        ui,
        IconKind::Laser,
        is_ribbon,
        if is_ribbon {
            crate::i18n::say("Mode: Fading Ribbon (click for Dot)")
        } else {
            crate::i18n::say("Mode: Dot (click for Ribbon)")
        },
        32.0,
    )
    .clicked()
    {
        app.tools.laser_mode = if is_ribbon {
            LaserMode::Dot
        } else {
            LaserMode::Ribbon
        };
    }
    pill_divider(ui, true);
    for c in [
        RgbaColor::rgb(255, 32, 56),
        RgbaColor::rgb(255, 140, 0),
        RgbaColor::rgb(255, 214, 0),
        RgbaColor::rgb(0, 214, 90),
        RgbaColor::rgb(0, 150, 255),
        RgbaColor::rgb(214, 40, 255),
    ] {
        let active = app.tools.laser_color == c;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        ui.painter().circle_filled(r.center(), 8.0, c.to_egui());
        if active {
            ui.painter()
                .circle_stroke(r.center(), 10.5, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            app.tools.laser_color = c;
        }
    }
}

/// Compact vertical Measure capsule strip (~36 px wide).
pub(super) fn show_measure_pill_contents_vertical(ui: &mut Ui, app: &mut NoteSysApp) {
    if dark_icon_button(
        ui,
        IconKind::Ruler,
        app.ruler.visible,
        crate::i18n::say("Toggle Ruler"),
        32.0,
    )
    .clicked()
    {
        app.ruler.visible = !app.ruler.visible;
    }
    if dark_icon_button(
        ui,
        IconKind::Compass,
        app.compass.active,
        crate::i18n::say("Toggle Compass"),
        32.0,
    )
    .clicked()
    {
        app.compass.active = !app.compass.active;
    }
    if dark_icon_button(
        ui,
        IconKind::Grid,
        app.snap.show_grid,
        crate::i18n::say("Toggle Snap Grid"),
        32.0,
    )
    .clicked()
    {
        app.snap.show_grid = !app.snap.show_grid;
        app.snap.snap_to_grid = app.snap.show_grid;
    }
    if dark_icon_button(
        ui,
        IconKind::Gear,
        false,
        crate::i18n::say("Calibrate Scale…"),
        32.0,
    )
    .clicked()
    {
        app.calibration_ui.open = true;
    }
}

pub(super) fn show_pen_pill_contents(ui: &mut Ui, app: &mut NoteSysApp, width: f32) {
    let mut slot = app.active_pen_slot;
    if crate::ui::widgets::segmented(ui, &mut slot, &[(0, "P1"), (1, "P2")]) {
        app.switch_pen_slot(slot);
    }
    ui.add_space(4.0);
    let active_index = PEN_CHOICES
        .iter()
        .position(|&(profile, icon, _, _)| {
            app.tools.pen_profile == profile
                && (profile != PenTool::Pencil
                    || app.tools.procreate_pen == (icon == IconKind::ProcreateNib))
        })
        .unwrap_or(0);
    let mut selected = active_index;
    let (_, active_icon, active_label, _) = PEN_CHOICES[active_index];
    let active_label = crate::i18n::say(active_label);

    // Where there is room, every pen has its own button instead of this menu.
    if width < 900.0 {
        let dd_id = ui.scope_id().with("pen_profile_rounded_dd");
        let dd_open = ui.data(|d| d.get_temp::<bool>(dd_id)).unwrap_or(false);
        let (dd_rect, dd_resp) = ui.allocate_exact_size(Vec2::new(146.0, 32.0), Sense::click());
        if dd_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let dd_fill = if dd_open {
            toolbar_active_pill()
        } else if dd_resp.hovered() {
            fill_soft()
        } else {
            fill_control()
        };
        ui.painter()
            .rect_filled(dd_rect, control_radius(12), dd_fill);
        ui.painter().rect_stroke(
            dd_rect,
            control_radius(12),
            Stroke::new(
                1.0_f32,
                if dd_open {
                    accent_color().gamma_multiply(0.55)
                } else {
                    Color32::TRANSPARENT
                },
            ),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            Rect::from_center_size(
                Pos2::new(dd_rect.left() + 18.0, dd_rect.center().y),
                Vec2::splat(20.0),
            ),
            active_icon,
            accent_ink(),
        );
        if dd_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let pen_clip = Rect::from_min_max(
            Pos2::new(dd_rect.left() + 32.0, dd_rect.top()),
            Pos2::new(
                (dd_rect.right() - 24.0).max(dd_rect.left() + 32.0),
                dd_rect.bottom(),
            ),
        );
        ui.painter().with_clip_rect(pen_clip).text(
            Pos2::new(dd_rect.left() + 34.0, dd_rect.center().y),
            egui::Align2::LEFT_CENTER,
            active_label,
            egui::FontId::new(12.5, semibold_family()),
            text_primary(),
        );
        crate::ui::live_icons::paint(
            ui,
            dd_resp.id,
            Rect::from_center_size(
                Pos2::new(dd_rect.right() - 13.0, dd_rect.center().y),
                Vec2::splat(12.0),
            ),
            if dd_open {
                "chevron-up"
            } else {
                "chevron-down"
            },
            text_secondary(),
        );
        let dd_clicked = dd_resp.tip("Choose pen tip style").clicked();
        if dd_clicked {
            ui.data_mut(|d| d.insert_temp(dd_id, !dd_open));
        }
        if dd_open {
            let mut picked_menu = false;
            let pop_area = egui::Area::new(dd_id.with("popover"))
                .order(egui::Order::Foreground)
                .fixed_pos(dd_rect.left_bottom() + Vec2::new(0.0, 6.0))
                .constrain_to(ui.ctx().content_rect().shrink(8.0))
                .show(ui.ctx(), |ui| {
                    crate::ui::surfaces::frame(
                        ui,
                        14,
                        crate::ui::surfaces::Elevation::Popover,
                        egui::Margin::same(4),
                        |ui| {
                            ui.set_min_width(240.0);
                            for (index, &(_, icon, label, description)) in
                                PEN_CHOICES.iter().enumerate()
                            {
                                use crate::ui::widgets::{Trail, menu_item};
                                let row = menu_item(
                                    ui,
                                    index == 0,
                                    Some(icon),
                                    label,
                                    Some(description),
                                    Trail::Check(index == active_index),
                                );
                                if row.clicked() {
                                    selected = index;
                                    picked_menu = true;
                                }
                            }
                        },
                    );
                });
            if picked_menu
                || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                || (pop_area.response.clicked_elsewhere() && !dd_clicked)
            {
                ui.data_mut(|d| d.insert_temp(dd_id, false));
            }
        }
    } else {
        for (index, &(_, icon, label, _)) in PEN_CHOICES.iter().enumerate() {
            let label = crate::i18n::say(label);
            if dark_icon_button(ui, icon, index == active_index, label, 36.0).clicked() {
                if index == active_index {
                    app.tools.show_pen_popover = !app.tools.show_pen_popover;
                }
                selected = index;
            }
        }
    }
    if selected != active_index {
        let (profile, icon, _, _) = PEN_CHOICES[selected];
        app.tools.pen_profile = profile;
        app.tools.procreate_pen = icon == IconKind::ProcreateNib;
        if app.tools.procreate_pen && app.tools.procreate_brush.is_none() {
            app.tools.procreate_brush = crate::model::brushes::list().first().map(|(id, _)| *id);
        }
    }
    rounded_pill_dropdown(
        ui,
        "pen_dash_pill",
        &mut app.tools.pen_dash,
        &crate::model::ink::DashStyle::ALL,
        |d| crate::i18n::say(d.label()),
        84.0,
        crate::i18n::say("Stroke pattern (Solid / Dashed / Dotted)"),
    );
    pen_fill_button(ui, app);
    if dark_icon_button(
        ui,
        IconKind::Gear,
        app.tools.show_pen_popover,
        crate::i18n::say("Pen settings"),
        BUTTON,
    )
    .clicked()
    {
        app.tools.show_pen_popover = !app.tools.show_pen_popover;
    }
    ui.add_space(4.0);

    // 3 Customizable Stroke-Width Presets (mm)
    for i in 0..3 {
        let mm = app.tools.pen_widths_mm[i];
        let active = app.tools.pen_width_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
        if active {
            ui.painter()
                .rect_filled(r, control_radius(8), toolbar_active_pill());
        }
        let thick = (mm * 2.8).clamp(1.4, 6.0);
        ui.painter().line_segment(
            [
                Pos2::new(r.left() + 9.0, r.center().y),
                Pos2::new(r.right() - 9.0, r.center().y),
            ],
            Stroke::new(
                thick,
                if active {
                    accent_ink()
                } else {
                    text_secondary()
                },
            ),
        );
        if resp
            .on_hover_ui(|ui| {
                ui.label(crate::i18n::fill("{mm} mm", &[&format_args!("{:.2}", mm)]));
            })
            .clicked()
        {
            app.tools.pen_width_idx = i;
        }
    }

    ui.separator();

    // Quick-color swatches + custom color wheel button
    for i in 0..app.tools.pen_colors.len() {
        let c = app.tools.pen_colors[i].to_egui();
        let active = app.tools.pen_color_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
        ui.painter().circle_filled(r.center(), 11.0, c);
        ui.painter().circle_stroke(
            r.center(),
            if active { 14.0 } else { 11.0 },
            Stroke::new(
                if active { 2.0_f32 } else { 0.0_f32 },
                if active {
                    accent_color()
                } else {
                    Color32::TRANSPARENT
                },
            ),
        );
        if resp.clicked() {
            if active {
                app.tools.show_color_popover = !app.tools.show_color_popover;
                app.tools.hex_input = app.tools.pen_colors[i].to_hex();
            } else {
                app.tools.pen_color_idx = i;
            }
        }
    }

    if crate::ui::icons::dark_icon_button(
        ui,
        crate::ui::icons::IconKind::Plus,
        false,
        crate::i18n::say("Color Wheel & Hex Input"),
        BUTTON,
    )
    .clicked()
    {
        app.tools.show_color_popover = !app.tools.show_color_popover;
        app.tools.hex_input = app.tools.active_pen_color().to_hex();
    }
}

pub(super) fn show_highlighter_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    crate::ui::widgets::toggle(
        ui,
        &mut app.tools.hl_straight_line,
        crate::i18n::say("Straight Line"),
    );
    ui.separator();
    for i in 0..3 {
        let mm = app.tools.hl_widths_mm[i];
        let active = app.tools.hl_width_idx == i;
        if ui.selectable_label(active, format!("{mm:.1}mm")).clicked() {
            app.tools.hl_width_idx = i;
        }
    }
    ui.separator();
    for i in 0..app.tools.hl_colors.len() {
        let c = app.tools.hl_colors[i].with_alpha(235).to_egui();
        let active = app.tools.hl_color_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
        ui.painter().circle_filled(r.center(), 11.0, c);
        if active {
            ui.painter()
                .circle_stroke(r.center(), 14.0, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            app.tools.hl_color_idx = i;
        }
    }
    if crate::ui::icons::dark_icon_button(
        ui,
        crate::ui::icons::IconKind::Plus,
        false,
        crate::i18n::say("Custom Highlighter Color"),
        38.0,
    )
    .clicked()
    {
        app.tools.show_color_popover = !app.tools.show_color_popover;
    }
    if crate::ui::icons::dark_icon_button(
        ui,
        crate::ui::icons::IconKind::ChevronDown,
        app.tools.show_pen_popover,
        crate::i18n::say("Settings and live preview"),
        38.0,
    )
    .clicked()
    {
        app.tools.show_pen_popover = !app.tools.show_pen_popover;
    }
}

/// Unified Apple-style rounded pill dropdown for canvas toolbars (delegates to `widgets::dropdown_with_tooltip`).
fn rounded_pill_dropdown<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut T,
    options: &[T],
    label_of: impl Fn(T) -> &'static str,
    width: f32,
    tooltip: &str,
) -> bool {
    let items: Vec<(T, &str)> = options.iter().map(|&opt| (opt, label_of(opt))).collect();
    crate::ui::widgets::dropdown_with_tooltip(
        ui,
        id_salt,
        label_of(*value),
        value,
        &items,
        width,
        Some(tooltip),
    )
}

pub(super) fn show_eraser_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    rounded_pill_dropdown(
        ui,
        "eraser_mode_pill",
        &mut app.tools.eraser_mode,
        &EraserMode::ALL,
        |m| crate::i18n::say(m.label()),
        128.0,
        crate::i18n::say("Eraser mode"),
    );

    crate::ui::widgets::toggle(
        ui,
        &mut app.tools.eraser_auto_deselect,
        crate::i18n::say("Auto-Deselect"),
    )
    .tip("Return to previous pen as soon as stylus/mouse lifts");
    ui.separator();
    // Selective Eraser Filter (GoodNotes-style per-layer type toggles)
    for (lbl, flag) in [
        (crate::i18n::say("Pen"), &mut app.tools.erase_filter.pen),
        (
            crate::i18n::say("Pencil"),
            &mut app.tools.erase_filter.pencil,
        ),
        ("HL", &mut app.tools.erase_filter.highlighter),
        (crate::i18n::say("Tape"), &mut app.tools.erase_filter.tape),
    ] {
        if crate::ui::widgets::tool_chip(ui, lbl, *flag)
            .tip(crate::i18n::fill("Toggle erasing {lbl} strokes", &[&lbl]))
            .clicked()
        {
            *flag = !*flag;
        }
    }
    if ui
        .button(
            RichText::new(crate::i18n::say("Clear Page"))
                .color(ACCENT_DANGER)
                .size(11.5),
        )
        .tip("Clear all strokes/objects on this page while keeping the page")
        .clicked()
        && let Some(doc) = app.active_doc_mut()
    {
        let p = doc.active_page;
        doc.push_undo_snapshot(p);
        if let Some(page) = doc.notebook.pages.get_mut(p) {
            page.strokes.clear();
            page.shapes.retain(|s| s.locked);
            page.text_boxes.retain(|t| t.locked);
            page.sticky_notes.retain(|s| s.locked);
            page.tape_strips.clear();
            page.bump_ink();
            page.bump_shape();
            doc.invalidate_quadtree(p);
            doc.notebook.touch();
            doc.dirty = true;
        }
    }

    ui.separator();

    // 3 circular size presets matching Screenshot 12
    for (i, rad) in [(0usize, 5.0f32), (1, 7.5), (2, 10.0)] {
        let active = app.tools.eraser_size_idx == i;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
        ui.painter().circle_filled(r.center(), rad, fill_control());
        ui.painter().circle_stroke(
            r.center(),
            rad,
            Stroke::new(
                2.0_f32,
                if active {
                    accent_ink()
                } else {
                    text_secondary()
                },
            ),
        );
        let eraser_mm = app.tools.eraser_sizes_mm[i];
        if resp
            .on_hover_ui(|ui| {
                ui.label(crate::i18n::fill(
                    "{eraser_mm} mm",
                    &[&format_args!("{:.1}", eraser_mm)],
                ));
            })
            .clicked()
        {
            app.tools.eraser_size_idx = i;
        }
    }
    if crate::ui::icons::dark_icon_button(
        ui,
        crate::ui::icons::IconKind::ChevronDown,
        app.tools.show_pen_popover,
        crate::i18n::say("Settings and live preview"),
        32.0,
    )
    .clicked()
    {
        app.tools.show_pen_popover = !app.tools.show_pen_popover;
    }
}

pub(super) fn show_tape_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    crate::ui::widgets::toggle(
        ui,
        &mut app.tools.tape_straight,
        crate::i18n::say("Straight Tape"),
    );
    rounded_pill_dropdown(
        ui,
        "tape_pattern_pill",
        &mut app.tools.tape_pattern,
        &crate::model::ink::TapePattern::ALL,
        |p| crate::i18n::say(p.label()),
        96.0,
        crate::i18n::say("Study tape decorative pattern"),
    );
    ui.separator();
    let palette = [
        RgbaColor::rgb(245, 212, 92),
        RgbaColor::rgb(135, 198, 250),
        RgbaColor::rgb(154, 230, 178),
        RgbaColor::rgb(248, 168, 188),
        RgbaColor::rgb(82, 86, 98),
    ];
    for c in palette {
        let active = app.tools.tape_color == c;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
        ui.painter().circle_filled(r.center(), 11.0, c.to_egui());
        if active {
            ui.painter()
                .circle_stroke(r.center(), 14.0, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            app.tools.tape_color = c;
        }
    }
    ui.separator();
    if ui.small_button(crate::i18n::say("Hide All")).clicked()
        && let Some(doc) = app.active_doc_mut()
    {
        let p = doc.active_page;
        if let Some(page) = doc.notebook.pages.get_mut(p) {
            for s in &mut page.tape_strips {
                s.revealed = false;
            }
            doc.dirty = true;
        }
    }
    if ui.small_button(crate::i18n::say("Reveal All")).clicked()
        && let Some(doc) = app.active_doc_mut()
    {
        let p = doc.active_page;
        if let Some(page) = doc.notebook.pages.get_mut(p) {
            for s in &mut page.tape_strips {
                s.revealed = true;
            }
            doc.dirty = true;
        }
    }
    if ui
        .small_button(crate::i18n::say("Tape to cards"))
        .tip("Every strip of tape on this page becomes a card with what is under it")
        .clicked()
    {
        let promoted = app.active_doc().and_then(|doc| {
            let pg = doc.notebook.pages.get(doc.active_page)?;
            Some((
                doc.notebook.title.clone(),
                crate::engine::anki_fsrs::promote_page_tape_to_flashcards(
                    doc.notebook.id,
                    &doc.notebook.title,
                    doc.active_page,
                    pg,
                ),
            ))
        });
        if let Some((title, cards)) = promoted {
            if cards.is_empty() {
                app.notify("Cover something with study tape first");
            } else {
                let cnt = cards.len();
                app.library.set_named(&title).cards.extend(cards);
                app.persist_library();
                app.notify(crate::i18n::fill(
                    "{} added to “{title}”",
                    &[&(crate::ui::count_of(cnt, "card")), &title],
                ));
            }
        }
    }
    if ui
        .button(
            RichText::new(crate::i18n::say("Remove All"))
                .color(ACCENT_DANGER)
                .size(11.5),
        )
        .clicked()
        && let Some(doc) = app.active_doc_mut()
    {
        let p = doc.active_page;
        doc.push_undo_snapshot(p);
        if let Some(page) = doc.notebook.pages.get_mut(p) {
            page.tape_strips.clear();
        }
    }
}

/// Drop a labelled x/y coordinate system, centred on the visible page, as editable line shapes.
pub(crate) fn insert_coordinate_system(app: &mut NoteSysApp) {
    use crate::model::ink::{ShapeKind, VectorShape};
    let color = app.tools.active_pen_color();
    let Some(doc) = app.active_doc_mut() else {
        return;
    };
    let page = doc
        .active_page
        .min(doc.notebook.pages.len().saturating_sub(1));
    let Some(pg) = doc.notebook.pages.get(page) else {
        return;
    };
    let (w, h) = pg.effective_dimensions_mm();
    let (cx, cy) = (w * 0.5, h * 0.5);
    let half = (w.min(h) * 0.42).floor();
    doc.push_undo_snapshot(page);
    let mk = |kind: ShapeKind, a: (f32, f32), b: (f32, f32), wd: f32| {
        VectorShape::simple(kind, vec![a, b], color, None, wd)
    };
    let mut shapes = vec![
        mk(ShapeKind::Arrow, (cx - half, cy), (cx + half, cy), 0.5),
        mk(ShapeKind::Arrow, (cx, cy + half), (cx, cy - half), 0.5),
    ];
    let step = 10.0;
    let mut k = step;
    while k < half - 2.0 {
        for s in [-1.0, 1.0] {
            shapes.push(mk(
                ShapeKind::Line,
                (cx + s * k, cy - 1.4),
                (cx + s * k, cy + 1.4),
                0.3,
            ));
            shapes.push(mk(
                ShapeKind::Line,
                (cx - 1.4, cy + s * k),
                (cx + 1.4, cy + s * k),
                0.3,
            ));
        }
        k += step;
    }
    doc.notebook.pages[page].shapes.extend(shapes);
    doc.notebook.touch();
    doc.dirty = true;
}

/// Is a flowchart connector selected (so the style controls act on it)?
pub(super) fn selected_connector(app: &NoteSysApp) -> bool {
    app.active_doc().is_some_and(|d| {
        d.notebook.pages.get(d.lasso.page_index).is_some_and(|p| {
            p.shapes.iter().any(|s| {
                d.lasso.shape_ids.contains(&s.id) && crate::model::connectors::is_connector(s.kind)
            })
        })
    })
}

/// Apply the route and arrowhead choices to the selected connectors.
pub(super) fn restyle_selected_connectors(app: &mut NoteSysApp) {
    let (route, heads) = (app.tools.connector_route, app.tools.connector_heads);
    let Some(doc) = app.active_doc_mut() else {
        return;
    };
    let page = doc.lasso.page_index;
    let ids: Vec<_> = doc
        .notebook
        .pages
        .get(page)
        .map(|p| {
            p.shapes
                .iter()
                .filter(|s| {
                    doc.lasso.shape_ids.contains(&s.id)
                        && crate::model::connectors::is_connector(s.kind)
                })
                .map(|s| s.id)
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    doc.push_undo_snapshot(page);
    for id in ids {
        crate::model::connectors::set_style(&mut doc.notebook.pages[page], id, route, heads);
    }
    doc.invalidate_quadtree(page);
    doc.notebook.touch();
    doc.dirty = true;
}

pub(super) fn show_shapes_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    let kinds = [
        ShapeKind::Line,
        ShapeKind::Arrow,
        ShapeKind::DoubleArrow,
        ShapeKind::Rectangle,
        ShapeKind::CloudedRectangle,
        ShapeKind::Circle,
        ShapeKind::Ellipse,
        ShapeKind::Triangle,
        ShapeKind::Pentagon,
        ShapeKind::Hexagon,
        ShapeKind::Polyline,
        ShapeKind::Spline,
        ShapeKind::Arc,
        ShapeKind::CalloutBox,
        ShapeKind::SpeechBubble,
        ShapeKind::Diamond,
        ShapeKind::Parallelogram,
        ShapeKind::Terminator,
        ShapeKind::Connector,
    ];
    let mut kind = app.tools.shape_kind;
    if crate::ui::preview::shape_picker_popup(ui, &mut kind, app.tools.shape_fill, &kinds) {
        app.tools.shape_kind = kind;
    }
    ui.separator();
    rounded_pill_dropdown(
        ui,
        "shape_dash",
        &mut app.shape_style.dash,
        &crate::model::ink::DashStyle::ALL,
        |d| crate::i18n::say(d.label()),
        84.0,
        crate::i18n::say("Stroke dash style"),
    );
    rounded_pill_dropdown(
        ui,
        "shape_hatch",
        &mut app.shape_style.hatch,
        &crate::model::ink::HatchPattern::ALL,
        |h| crate::i18n::say(h.label()),
        96.0,
        crate::i18n::say("Shape fill pattern"),
    );
    rounded_pill_dropdown(
        ui,
        "shape_end_arrow",
        &mut app.shape_style.end_arrow,
        &crate::model::ink::ArrowHead::ALL,
        |a| crate::i18n::say(a.label()),
        84.0,
        crate::i18n::say("Arrowhead style"),
    );
    ui.add(
        crate::ui::widgets::LiquidSlider::new(&mut app.shape_style.opacity, 0.1..=1.0)
            .text("α")
            .show_value(false),
    )
    .tip(crate::i18n::fill(
        "Opacity {}%",
        &[&format_args!("{:.0}", app.shape_style.opacity * 100.0)],
    ));
    if crate::model::connectors::is_connector(app.tools.shape_kind) || selected_connector(app) {
        ui.separator();
        use crate::model::connectors::Route;
        let mut route = app.tools.connector_route;
        let mut changed = crate::ui::widgets::segmented(
            ui,
            &mut route,
            &[
                (Route::Elbow, crate::i18n::say("Elbow")),
                (Route::Straight, crate::i18n::say("Straight")),
                (Route::Curved, crate::i18n::say("Curved")),
            ],
        );
        let mut heads = app.tools.connector_heads;
        changed |= crate::ui::widgets::segmented(
            ui,
            &mut heads,
            &[
                (0u8, crate::i18n::say("Plain")),
                (1u8, crate::i18n::say("Arrow")),
                (2u8, crate::i18n::say("Both")),
            ],
        );
        if changed {
            app.tools.connector_route = route;
            app.tools.connector_heads = heads;
            restyle_selected_connectors(app);
        }
    }
    ui.separator();
    if crate::ui::icons::dark_icon_button(
        ui,
        IconKind::Grid,
        false,
        crate::i18n::say("Insert a coordinate system (x / y axes with ticks)"),
        38.0,
    )
    .clicked()
    {
        insert_coordinate_system(app);
    }
    ui.separator();
    // Fill toggle shows what it does: the current shape, outlined or filled.
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::splat(crate::ui::grid::CONTROL), Sense::click());
    if app.tools.shape_fill {
        ui.painter()
            .rect_filled(rect, control_radius(8), toolbar_active_pill());
    }
    let ink = if app.tools.shape_fill {
        accent_ink()
    } else {
        icon_fg()
    };
    let c = RgbaColor {
        r: ink.r(),
        g: ink.g(),
        b: ink.b(),
        a: 255,
    };
    crate::ui::preview::paint_shape_swatch(
        ui.painter(),
        rect.shrink(6.0),
        app.tools.shape_kind,
        c,
        app.tools.shape_fill.then_some(RgbaColor { a: 150, ..c }),
    );
    if resp
        .tip(if app.tools.shape_fill {
            crate::i18n::say("Filled")
        } else {
            crate::i18n::say("Outline only")
        })
        .clicked()
    {
        app.tools.shape_fill = !app.tools.shape_fill;
    }
}

/// Fill toggle for the pen: a hand-drawn loop, outlined or filled.
fn pen_fill_button(ui: &mut Ui, app: &mut NoteSysApp) {
    let on = app.tools.pen_fill;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::splat(crate::ui::grid::CONTROL), Sense::click());
    if on || resp.hovered() {
        ui.painter()
            .rect_filled(rect, control_radius(8), toolbar_active_pill());
    }
    let ink = if on { accent_ink() } else { icon_fg() };
    let c = RgbaColor::rgb(ink.r(), ink.g(), ink.b());
    crate::ui::preview::paint_shape_swatch(
        ui.painter(),
        rect.shrink(8.0),
        ShapeKind::Ellipse,
        c,
        on.then_some(RgbaColor { a: 150, ..c }),
    );
    if resp
        .tip(if on {
            crate::i18n::say("Filling what the pen encloses")
        } else {
            crate::i18n::say("Fill what the pen encloses")
        })
        .clicked()
    {
        app.tools.pen_fill = !on;
    }
}

pub(super) fn show_sticky_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    // Vivid sticky-note palette.
    let pastels = [
        RgbaColor::rgb(255, 128, 128),
        RgbaColor::rgb(255, 184, 96),
        RgbaColor::rgb(255, 228, 64),
        RgbaColor::rgb(120, 232, 124),
        RgbaColor::rgb(88, 226, 208),
        RgbaColor::rgb(110, 188, 255),
        RgbaColor::rgb(184, 150, 255),
        RgbaColor::rgb(255, 140, 210),
        RgbaColor::rgb(214, 218, 224),
    ];
    for c in pastels {
        let active = app.tools.sticky_color == c;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
        ui.painter()
            .rect_filled(r.shrink(2.0), CornerRadius::same(4), c.to_egui());
        if active {
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(4),
                Stroke::new(2.0_f32, accent_color()),
                egui::StrokeKind::Outside,
            );
        }
        if resp.clicked() {
            app.tools.sticky_color = c;
        }
    }
}

/// Insert a table on the visible page: ruled cells (line shapes) with an editable text box in each.
pub(crate) fn insert_table(app: &mut NoteSysApp, rows: usize, cols: usize) {
    use crate::model::ink::{ShapeKind, VectorShape};
    let color = app.tools.active_pen_color();
    let size = app.tools.text_font_size.clamp(8.0, 18.0);
    let Some(doc) = app.active_doc_mut() else {
        return;
    };
    let page = doc
        .active_page
        .min(doc.notebook.pages.len().saturating_sub(1));
    let Some(pg) = doc.notebook.pages.get(page) else {
        return;
    };
    let (w, h) = pg.effective_dimensions_mm();
    let (rows, cols) = (rows.clamp(1, 20), cols.clamp(1, 10));
    let cell_w = ((w - 30.0) / cols as f32).clamp(14.0, 60.0);
    let cell_h = (size * 0.3528 * 2.2).max(9.0);
    let (tw, th) = (cell_w * cols as f32, cell_h * rows as f32);
    let (x0, y0) = ((w - tw) * 0.5, (h * 0.3).min(h - th - 10.0).max(10.0));
    doc.push_undo_snapshot(page);
    let line = |a: (f32, f32), b: (f32, f32)| {
        VectorShape::simple(ShapeKind::Line, vec![a, b], color, None, 0.35)
    };
    let mut shapes = Vec::new();
    for r in 0..=rows {
        shapes.push(line(
            (x0, y0 + cell_h * r as f32),
            (x0 + tw, y0 + cell_h * r as f32),
        ));
    }
    for c in 0..=cols {
        shapes.push(line(
            (x0 + cell_w * c as f32, y0),
            (x0 + cell_w * c as f32, y0 + th),
        ));
    }
    doc.notebook.pages[page].shapes.extend(shapes);
    for r in 0..rows {
        for c in 0..cols {
            doc.notebook.pages[page].text_boxes.push(TextBox {
                id: uuid::Uuid::new_v4(),
                x: x0 + cell_w * c as f32 + 0.5,
                y: y0 + cell_h * r as f32 + 0.5,
                width: cell_w - 1.0,
                height: cell_h - 1.0,
                text: String::new(),
                font_size_pt: size,
                color,
                ..Default::default()
            });
        }
    }
    doc.notebook.touch();
    doc.dirty = true;
}

pub(super) fn show_textbox_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    crate::ui::widgets::toggle(
        ui,
        &mut app.tools.pin_text_tool,
        crate::i18n::say("Pin Text"),
    )
    .tip("Keep Text tool active to place multiple consecutive text boxes");
    ui.separator();
    pill_label(
        ui,
        RichText::new(crate::i18n::say("Table"))
            .size(14.0)
            .color(text_secondary()),
    );
    let (mut rows, mut cols): (usize, usize) = ui
        .data(|d| d.get_temp(egui::Id::unique("table_dims")))
        .unwrap_or((4, 3));
    ui.add(
        egui::DragValue::new(&mut rows)
            .range(1..=20)
            .suffix(crate::i18n::say(" rows")),
    );
    ui.add(
        egui::DragValue::new(&mut cols)
            .range(1..=10)
            .suffix(crate::i18n::say(" cols")),
    );
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("table_dims"), (rows, cols)));
    if crate::ui::icons::dark_icon_button(
        ui,
        IconKind::Grid,
        false,
        crate::i18n::say("Insert a table of editable cells on this page"),
        38.0,
    )
    .clicked()
    {
        insert_table(app, rows, cols);
    }
    ui.separator();
    show_textbox_pill_hint(ui);
}

pub(super) fn show_textbox_pill_hint(ui: &mut Ui) {
    // GoodNotes shows only a hint here; all formatting lives in the capsule above the box.
    pill_label(
        ui,
        RichText::new(crate::i18n::say(
            "Tap anywhere on the page to add a text box",
        ))
        .size(12.5)
        .color(text_secondary()),
    );
}

pub(super) fn show_laser_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    ui.selectable_value(
        &mut app.tools.laser_mode,
        LaserMode::Dot,
        crate::i18n::say("Dot"),
    );
    ui.selectable_value(
        &mut app.tools.laser_mode,
        LaserMode::Ribbon,
        crate::i18n::say("Fading Ribbon"),
    );
    ui.separator();
    for &st in &crate::model::settings::LaserStyle::ALL {
        ui.selectable_value(&mut app.tools.laser_style, st, crate::i18n::say(st.label()));
    }
    ui.add(
        crate::ui::widgets::LiquidSlider::new(&mut app.tools.laser_fade_secs, 0.5..=4.0)
            .text(crate::i18n::say("Fade s")),
    );
    ui.separator();
    for c in [
        RgbaColor::rgb(255, 32, 56),
        RgbaColor::rgb(255, 140, 0),
        RgbaColor::rgb(255, 214, 0),
        RgbaColor::rgb(0, 214, 90),
        RgbaColor::rgb(0, 150, 255),
        RgbaColor::rgb(214, 40, 255),
    ] {
        let active = app.tools.laser_color == c;
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
        ui.painter().circle_filled(r.center(), 7.5, c.to_egui());
        if active {
            ui.painter()
                .circle_stroke(r.center(), 9.5, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.clicked() {
            app.tools.laser_color = c;
        }
    }
}

pub(super) fn show_measure_pill_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::model::measurements::MeasurementKind;
    crate::ui::curves::menu(ui, app);
    for &k in &MeasurementKind::ALL {
        ui.selectable_value(
            &mut app.measure_ui.active_kind,
            k,
            crate::i18n::say(k.label()),
        );
    }
    if app.measure_ui.active_kind == MeasurementKind::Volume {
        ui.separator();
        ui.label(crate::i18n::say("Depth:"));
        ui.add(
            egui::DragValue::new(&mut app.measure_ui.depth_real)
                .range(0.01..=10000.0)
                .speed(0.1),
        );
    }
    ui.separator();
    if ui
        .button(crate::i18n::say("Calibrate Scale\u{2026}"))
        .clicked()
    {
        app.calibration_ui.open = true;
    }
    ui.separator();
    if crate::ui::widgets::toggle(ui, &mut app.snap.show_grid, crate::i18n::say("Grid")).changed() {
        app.snap.snap_to_grid = app.snap.show_grid;
    }
    crate::ui::widgets::toggle(
        ui,
        &mut app.snap.snap_to_annotations,
        crate::i18n::say("Snap Ann"),
    );
    crate::ui::widgets::toggle(
        ui,
        &mut app.snap.snap_to_content,
        crate::i18n::say("Snap PDF"),
    );
    crate::ui::widgets::toggle(
        ui,
        &mut app.protractor.visible,
        crate::i18n::say("Protractor"),
    );
    crate::ui::widgets::toggle(ui, &mut app.ruler.visible, crate::i18n::say("Ruler"));
    crate::ui::widgets::toggle(ui, &mut app.compass.active, crate::i18n::say("Compass"));
    crate::ui::widgets::toggle(
        ui,
        &mut app.set_square.active,
        crate::i18n::say("Set Square"),
    );
    if app.set_square.active {
        let mut deg45 =
            app.set_square.kind == crate::ui::canvas::instruments::SetSquareKind::Deg45_45_90;
        if crate::ui::widgets::toggle(ui, &mut deg45, "45-45-90").changed() {
            app.set_square.kind = if deg45 {
                crate::ui::canvas::instruments::SetSquareKind::Deg45_45_90
            } else {
                crate::ui::canvas::instruments::SetSquareKind::Deg30_60_90
            };
        }
    }
    if !app.measure_ui.draft_points.is_empty() && ui.button(crate::i18n::say("Finish")).clicked() {
        let tab = app.active_tab;
        if let Some(doc) = app.open_docs.get_mut(tab)
            && let Some(p_idx) = app.measure_ui.draft_page
        {
            let pts = std::mem::take(&mut app.measure_ui.draft_points);
            app.measure_ui.draft_page = None;
            let mut m = crate::model::measurements::Measurement::new(
                app.measure_ui.active_kind,
                pts,
                app.tools.active_pen_color(),
            );
            m.depth_real = app.measure_ui.depth_real;
            m.layer_id = doc.notebook.active_layer_id;
            doc.push_undo_snapshot(p_idx);
            doc.notebook.pages[p_idx].measurements.push(m);
            doc.dirty = true;
        }
    }
}
