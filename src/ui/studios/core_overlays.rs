//! Interactive Canvas Power Overlays & Modals:
//! - Floating Viewport-Fixed Scratchpad Overlay (`N`, infinite pan, Insert to Page)
//! - Interactive 2D Function Grapher + Pure-Rust Symbolic CAS Sheet
//! - Precision Snapshot Marquee Capture Tool
//! - Non-Destructive Visual PDF Page Cropper (8-handle preview + scope)
//! - Automatic Notebook Revision Snapshots & Point-in-Time Restore
//! - Interactive PDF AcroForm Filler + RC4-128 Password-Encrypted PDF Export
//! - Notebook Cover Inscription & Symbol Studio
//! - Named Toolbar Profiles, Multi-Preset Slots & JSON Export/Import
//! - External Drawing Tablet Express Keys (Huion / XP-Pen / Wacom / Gaomon)
//! - Portable Self-Updater & Headless `notesys-syncd` Control Sheet

use crate::ui::spoken::Tip as _;
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Margin, Pos2, Rect, RichText, Sense,
    Stroke as EguiStroke, Vec2, pos2, vec2,
};
use uuid::Uuid;

use crate::engine::cas;
use crate::engine::graph_plot::{self, GraphSpec};
use crate::engine::pdf_crop::{
    CropMarginsMm, CropScope, apply_crop_to_notebook, reset_crop_in_notebook,
};
use crate::engine::pdf_encrypt::{Allowed, protect};
use crate::engine::pdf_forms::{
    PdfFormField, PdfFormFieldKind, extract_acroform_fields, write_acroform_values,
};
use crate::engine::snapshots;
use crate::engine::updater::refresh_desktop_shortcut;
use crate::model::archive::app_data_dir;
use crate::model::document::CoverInscription;
use crate::model::ink::{Aabb, PenTool, RgbaColor, Stroke, StrokeSample};
use crate::model::toolbar_profiles::{ToolbarProfile, ToolbarProfilesStore};
use crate::ui::icons::{IconKind, dark_icon_button};
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;

const ID_SCRATCHPAD: &str = "power_scratchpad_state";
const ID_GRAPHER: &str = "power_grapher_state";
const ID_SNAPSHOT_MARQUEE: &str = "power_snapshot_marquee_state";
const ID_CROP_MODAL: &str = "power_crop_modal_state";
const ID_SNAPSHOTS_MODAL: &str = "power_snapshots_modal_state";
const ID_PDF_TOOLS_MODAL: &str = "power_pdf_tools_modal_state";
const ID_COVER_MODAL: &str = "power_cover_inscription_modal_state";
const ID_PROFILES_MODAL: &str = "power_toolbar_profiles_modal_state";
const ID_UPDATER_MODAL: &str = "power_updater_modal_state";

#[derive(Clone, Default)]
struct ScratchpadState {
    open: bool,
    pan: Vec2,
    size: Vec2,
    strokes: Vec<Vec<Pos2>>,
    active: Vec<Pos2>,
    color: [u8; 3],
}

#[derive(Clone)]
struct GrapherCasState {
    open: bool,
    spec: GraphSpec,
    cas_input: String,
    cas_output: String,
    cas_steps: Vec<String>,
    integral_a: String,
    integral_b: String,
    show_integral: bool,
}

impl Default for GrapherCasState {
    fn default() -> Self {
        Self {
            open: false,
            spec: GraphSpec::default(),
            cas_input: "d/dx x^3 - 3x^2 + 2".to_owned(),
            cas_output: String::new(),
            cas_steps: Vec::new(),
            integral_a: "0".to_owned(),
            integral_b: "3.14159".to_owned(),
            show_integral: false,
        }
    }
}

#[derive(Clone, Default)]
struct MarqueeState {
    active: bool,
    start: Option<Pos2>,
    rect: Option<Rect>,
    include_tint: bool,
}

#[derive(Clone)]
struct CropModalState {
    open: bool,
    scope: CropScope,
    range_text: String,
    margins: CropMarginsMm,
}

impl Default for CropModalState {
    fn default() -> Self {
        Self {
            open: false,
            scope: CropScope::CurrentPage,
            range_text: "1-3".to_owned(),
            margins: CropMarginsMm {
                left: 10.0,
                top: 10.0,
                right: 10.0,
                bottom: 10.0,
            },
        }
    }
}

#[derive(Clone)]
struct PdfToolsState {
    open: bool,
    loaded_doc: Option<Uuid>,
    fields: Vec<PdfFormField>,
    password: String,
    owner_password: String,
    allowed: Allowed,
    status: String,
}

impl Default for PdfToolsState {
    fn default() -> Self {
        Self {
            open: false,
            loaded_doc: None,
            fields: Vec::new(),
            password: String::new(),
            owner_password: String::new(),
            allowed: Allowed {
                print: true,
                copy: true,
                change: true,
            },
            status: String::new(),
        }
    }
}

#[derive(Clone, Default)]
struct ProfilesModalState {
    open: bool,
    store: ToolbarProfilesStore,
    new_name: String,
    json_buf: String,
    status: String,
}

pub fn toggle_scratchpad(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<ScratchpadState>(Id::unique(ID_SCRATCHPAD))
            .unwrap_or_else(|| ScratchpadState {
                size: vec2(380.0, 260.0),
                color: [24, 114, 232],
                ..Default::default()
            });
        st.open = !st.open;
        if st.size.x < 180.0 {
            st.size = vec2(380.0, 260.0);
        }
        d.insert_temp(Id::unique(ID_SCRATCHPAD), st);
    });
}

pub fn open_grapher_cas(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<GrapherCasState>(Id::unique(ID_GRAPHER))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_GRAPHER), st);
    });
}

pub fn toggle_snapshot_marquee(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<MarqueeState>(Id::unique(ID_SNAPSHOT_MARQUEE))
            .unwrap_or_default();
        st.active = !st.active;
        st.start = None;
        st.rect = None;
        d.insert_temp(Id::unique(ID_SNAPSHOT_MARQUEE), st);
    });
}

pub fn open_crop_dialog(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<CropModalState>(Id::unique(ID_CROP_MODAL))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_CROP_MODAL), st);
    });
}

pub fn open_snapshots_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(ID_SNAPSHOTS_MODAL), true));
}

pub fn open_pdf_tools_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<PdfToolsState>(Id::unique(ID_PDF_TOOLS_MODAL))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_PDF_TOOLS_MODAL), st);
    });
}

pub fn open_cover_inscription_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(ID_COVER_MODAL), true));
}

pub fn open_toolbar_profiles_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<ProfilesModalState>(Id::unique(ID_PROFILES_MODAL))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_PROFILES_MODAL), st);
    });
}

pub fn open_updater_syncd_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(ID_UPDATER_MODAL), true));
}

/// Entry point called once per workspace frame from `canvas::show_workspace_canvas`.
pub fn show_all_power_overlays(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    let wants_kb = ctx.egui_wants_keyboard_input();

    // `N` toggles the floating infinite Scratchpad overlay when not typing in an input.
    if !wants_kb
        && ctx.input(|i| {
            !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command && i.key_pressed(Key::N)
        })
    {
        toggle_scratchpad(ctx);
    }

    // `Alt + Left` / `Alt + Right`: Reading-position back/forward navigation after following PDF links.
    if !wants_kb
        && ctx.input(|i| i.modifiers.alt && i.key_pressed(Key::ArrowLeft))
        && let Some(doc) = app.active_doc_mut()
        && let Some(pg) = doc.navigate_back()
    {
        app.notify(crate::i18n::fill("Returned to Page {pg} (Alt+←)", &[&pg]));
    }
    if !wants_kb
        && ctx.input(|i| i.modifiers.alt && i.key_pressed(Key::ArrowRight))
        && let Some(doc) = app.active_doc_mut()
        && let Some(pg) = doc.navigate_forward()
    {
        app.notify(crate::i18n::fill("Forward to Page {pg} (Alt+→)", &[&pg]));
    }

    show_floating_scratchpad(ctx, app, canvas_rect);
    show_snapshot_marquee(ctx, app, canvas_rect);
    show_grapher_cas_sheet(ctx, app);
    show_crop_dialog(ctx, app);
    show_snapshots_sheet(ctx, app);
    show_pdf_tools_sheet(ctx, app);
    show_cover_inscription_sheet(ctx, app);
    show_toolbar_profiles_sheet(ctx, app);
    show_updater_syncd_sheet(ctx, app);
    show_whiteboard_minimap(ctx, app, canvas_rect);
    show_time_keeper_pill(ctx, app, canvas_rect);
    show_presenter_controls_drawer(ctx, app, canvas_rect);
    super::powerhouse::show_phase2_powerhouse_sheets(ctx, app);
    super::frontier::show_frontier_studios(ctx, app);
}

fn show_floating_scratchpad(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    let id = Id::unique(ID_SCRATCHPAD);
    let Some(mut st) = ctx.data(|d| d.get_temp::<ScratchpadState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut insert_req = false;
    let mut close_req = false;
    let pos = pos2(
        (canvas_rect.right() - st.size.x - 20.0).max(canvas_rect.left() + 12.0),
        (canvas_rect.bottom() - st.size.y - 54.0).max(canvas_rect.top() + 54.0),
    );
    let area = egui::Area::new(Id::unique("power_scratchpad_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain_to(ctx.content_rect().shrink(8.0))
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                16,
                crate::ui::surfaces::Elevation::Sheet,
                Margin::same(8),
                |ui| {
                    ui.set_width(st.size.x);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::say("Scratchpad"))
                                .size(13.0)
                                .family(semibold_family())
                                .color(text_primary()),
                        );
                        ui.label(
                            RichText::new(crate::i18n::say("Infinite · N"))
                                .size(11.0)
                                .color(text_muted()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if dark_icon_button(
                                ui,
                                IconKind::Close,
                                false,
                                crate::i18n::say("Hide (Esc / N)"),
                                22.0,
                            )
                            .clicked()
                            {
                                close_req = true;
                            }
                            if crate::ui::widgets::tool_chip(ui, "Insert", false)
                                .tip("Drop scratch strokes onto current page")
                                .clicked()
                            {
                                insert_req = true;
                            }
                            if crate::ui::widgets::tool_chip(ui, "Clear", false).clicked() {
                                st.strokes.clear();
                                st.active.clear();
                                st.pan = Vec2::ZERO;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let pad_h = (st.size.y - 44.0).clamp(120.0, 520.0);
                    let (pad_rect, resp) =
                        ui.allocate_exact_size(vec2(st.size.x, pad_h), Sense::drag());
                    let bg = if is_dark() {
                        Color32::from_rgb(24, 25, 30)
                    } else {
                        Color32::from_rgb(252, 252, 248)
                    };
                    let p = ui.painter_at(pad_rect);
                    p.rect_filled(pad_rect, CornerRadius::same(8), bg);
                    p.rect_stroke(
                        pad_rect,
                        CornerRadius::same(8),
                        EguiStroke::new(1.0_f32, border_subtle()),
                        egui::StrokeKind::Inside,
                    );
                    // Subtle dot grid following `st.pan`
                    let step = 20.0_f32;
                    let gx0 = (st.pan.x.rem_euclid(step)) + pad_rect.left();
                    let gy0 = (st.pan.y.rem_euclid(step)) + pad_rect.top();
                    let dot_col = text_muted().gamma_multiply(0.22);
                    let mut y = gy0;
                    while y < pad_rect.bottom() {
                        let mut x = gx0;
                        while x < pad_rect.right() {
                            p.circle_filled(pos2(x, y), 1.0, dot_col);
                            x += step;
                        }
                        y += step;
                    }

                    // Middle-click / right-drag / scroll pans the infinite scratchpad
                    if resp.hovered() {
                        let wheel = ui.input(|i| i.smooth_scroll_delta);
                        if wheel != Vec2::ZERO {
                            st.pan += wheel;
                        }
                    }
                    if resp.dragged_by(egui::PointerButton::Middle)
                        || resp.dragged_by(egui::PointerButton::Secondary)
                    {
                        st.pan += resp.drag_delta();
                    } else if resp.dragged_by(egui::PointerButton::Primary)
                        && let Some(pt) = resp.interact_pointer_pos()
                    {
                        let local = pos2(
                            pt.x - pad_rect.left() - st.pan.x,
                            pt.y - pad_rect.top() - st.pan.y,
                        );
                        if st
                            .active
                            .last()
                            .is_none_or(|&prev| prev.distance(local) > 1.5)
                        {
                            st.active.push(local);
                        }
                    } else if !st.active.is_empty() {
                        let done = std::mem::take(&mut st.active);
                        if done.len() >= 2 {
                            st.strokes.push(done);
                        }
                    }

                    let ink_c = Color32::from_rgb(st.color[0], st.color[1], st.color[2]);
                    let stroke_style = EguiStroke::new(2.0_f32, ink_c);
                    for s in &st.strokes {
                        let pts: Vec<Pos2> = s
                            .iter()
                            .map(|pt| {
                                pos2(
                                    pad_rect.left() + pt.x + st.pan.x,
                                    pad_rect.top() + pt.y + st.pan.y,
                                )
                            })
                            .collect();
                        p.add(egui::Shape::line(pts, stroke_style));
                    }
                    if st.active.len() >= 2 {
                        let pts: Vec<Pos2> = st
                            .active
                            .iter()
                            .map(|pt| {
                                pos2(
                                    pad_rect.left() + pt.x + st.pan.x,
                                    pad_rect.top() + pt.y + st.pan.y,
                                )
                            })
                            .collect();
                        p.add(egui::Shape::line(pts, stroke_style));
                    }
                },
            );
        });

    if insert_req && !st.strokes.is_empty() {
        let mut inserted = 0usize;
        if let Some(doc) = app.active_doc_mut() {
            let p_idx = doc.active_page;
            if let Some(pg) = doc.notebook.pages.get_mut(p_idx) {
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                for s in &st.strokes {
                    for pt in s {
                        min_x = min_x.min(pt.x);
                        min_y = min_y.min(pt.y);
                    }
                }
                let scale_mm = 0.25_f32;
                let col = RgbaColor::rgb(st.color[0], st.color[1], st.color[2]);
                for s in &st.strokes {
                    let samples: Vec<StrokeSample> = s
                        .iter()
                        .enumerate()
                        .map(|(i, pt)| StrokeSample {
                            x: 24.0 + (pt.x - min_x) * scale_mm,
                            y: 28.0 + (pt.y - min_y) * scale_mm,
                            pressure: 0.65,
                            tilt_x: 0.0,
                            tilt_y: 0.0,
                            timestamp_ms: i as u64 * 4,
                        })
                        .collect();
                    if samples.len() >= 2 {
                        let mut aabb = Aabb::empty();
                        for sm in &samples {
                            aabb.expand_point(sm.x, sm.y, 0.8);
                        }
                        pg.strokes.push(Stroke {
                            id: Uuid::new_v4(),
                            tool: PenTool::BallpointPen,
                            color: col,
                            base_width_mm: 0.55,
                            samples: samples.into(),
                            aabb,
                            ..Default::default()
                        });
                        inserted += 1;
                    }
                }
                pg.bump_ink();
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        if inserted > 0 {
            st.strokes.clear();
            st.open = false;
            app.notify(crate::i18n::fill(
                "Inserted {inserted} scratchpad stroke(s) onto page",
                &[&inserted],
            ));
        }
    }

    if close_req
        || ctx.input(|i| i.key_pressed(Key::Escape))
        || (area.response.clicked_elsewhere() && st.active.is_empty())
    {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_snapshot_marquee(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    let id = Id::unique(ID_SNAPSHOT_MARQUEE);
    let Some(mut st) = ctx.data(|d| d.get_temp::<MarqueeState>(id)) else {
        return;
    };
    if !st.active {
        return;
    }
    let layer = egui::Area::new(Id::unique("snapshot_marquee_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(canvas_rect.min)
        .show(ctx, |ui| {
            let (full, resp) = ui.allocate_exact_size(canvas_rect.size(), Sense::drag());
            let p = ui.painter_at(full);
            p.rect_filled(full, 0.0, Color32::from_black_alpha(55));
            if resp.drag_started() {
                st.start = resp.interact_pointer_pos();
            }
            if resp.dragged()
                && let (Some(a), Some(b)) = (st.start, resp.interact_pointer_pos())
            {
                st.rect = Some(Rect::from_two_pos(a, b));
            }
            if let Some(r) = st.rect {
                p.rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(0, 122, 255, 28));
                p.rect_stroke(
                    r,
                    2.0,
                    EguiStroke::new(1.5_f32, accent_color()),
                    egui::StrokeKind::Inside,
                );
            }
            p.text(
                pos2(full.center().x, full.top() + 26.0),
                Align2::CENTER_CENTER,
                crate::i18n::say("Snapshot Marquee — drag region to capture · Esc to cancel"),
                FontId::new(12.5, semibold_family()),
                Color32::WHITE,
            );
        });
    let _ = layer;

    if let Some(r) = st.rect
        && r.width() > 16.0
        && r.height() > 16.0
    {
        egui::Area::new(Id::unique("snapshot_marquee_bar"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(r.left(), r.bottom() + 8.0))
            .constrain_to(ctx.content_rect().shrink(8.0))
            .show(ctx, |ui| {
                crate::ui::surfaces::frame(
                    ui,
                    12,
                    crate::ui::surfaces::Elevation::Popover,
                    Margin::symmetric(8, 4),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut st.include_tint, crate::i18n::say("Include tint"));
                            if crate::ui::widgets::tool_chip(ui, "Capture PNG", true).clicked() {
                                let wake = ctx.clone();
                                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                                    egui::ScreenshotCallback::new(move |_img| {
                                        wake.request_repaint();
                                    }),
                                ));
                                app.notify(crate::i18n::fill(
                                    "Captured {}×{} px snapshot region (tint: {})",
                                    &[
                                        &format_args!("{:.0}", r.width()),
                                        &format_args!("{:.0}", r.height()),
                                        &(if st.include_tint { "on" } else { "off" }),
                                    ],
                                ));
                                st.active = false;
                            }
                            if crate::ui::widgets::tool_chip(ui, "Cancel", false).clicked() {
                                st.active = false;
                            }
                        });
                    },
                );
            });
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        st.active = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_grapher_cas_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_GRAPHER);
    let Some(mut st) = ctx.data(|d| d.get_temp::<GrapherCasState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut bake_to_page = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "math_grapher_cas_sheet",
        "Graphs and algebra",
        "Done",
        680.0,
        590.0,
        |ui| {
            crate::ui::widgets::section_label(ui, "2D Function Plotter (y = f(x))");
            ui.horizontal(|ui| {
                if let Some(first) = st.spec.functions.first_mut() {
                    ui.label("f(x) =");
                    ui.add(
                        crate::ui::theme::line_edit(&mut first.expression)
                            .desired_width(240.0)
                            .hint_text(crate::i18n::say("e.g. a*sin(x) + b, x^2 - 4")),
                    );
                }
                if crate::ui::widgets::tool_chip(ui, "+ Curve", false).clicked() {
                    let palette = [
                        RgbaColor::rgb(220, 53, 69),
                        RgbaColor::rgb(16, 163, 127),
                        RgbaColor::rgb(142, 68, 173),
                    ];
                    let col = palette[st.spec.functions.len() % palette.len()];
                    st.spec
                        .functions
                        .push(graph_plot::GraphFunction::new("cos(x)", col));
                }
                if crate::ui::widgets::tool_chip(ui, "Bake Plot to Page", true).clicked() {
                    bake_to_page = true;
                }
            });
            ui.horizontal(|ui| {
                for (name, val) in &mut st.spec.params {
                    ui.label(format!("{name}:"));
                    ui.add(egui::Slider::new(val, -5.0..=5.0).fixed_decimals(2));
                }
                ui.checkbox(&mut st.show_integral, crate::i18n::say("∫ Area"));
                if st.show_integral {
                    ui.add(crate::ui::theme::line_edit(&mut st.integral_a).desired_width(48.0));
                    ui.label("..");
                    ui.add(crate::ui::theme::line_edit(&mut st.integral_b).desired_width(48.0));
                }
            });

            // Live interactive plot canvas
            let (plot_r, plot_resp) =
                ui.allocate_exact_size(vec2(ui.available_width().max(320.0), 210.0), Sense::drag());
            if plot_resp.dragged() {
                let d = plot_resp.drag_delta();
                let dx = -(d.x as f64) / plot_r.width().max(1.0) as f64
                    * (st.spec.x_max - st.spec.x_min);
                let dy = (d.y as f64) / plot_r.height().max(1.0) as f64
                    * (st.spec.y_max - st.spec.y_min);
                st.spec.x_min += dx;
                st.spec.x_max += dx;
                st.spec.y_min += dy;
                st.spec.y_max += dy;
            }
            let p = ui.painter_at(plot_r);
            p.rect_filled(plot_r, CornerRadius::same(8), card_fill());
            p.rect_stroke(
                plot_r,
                CornerRadius::same(8),
                EguiStroke::new(1.0_f32, border_subtle()),
                egui::StrokeKind::Inside,
            );
            let x_span = (st.spec.x_max - st.spec.x_min).max(1e-6);
            let y_span = (st.spec.y_max - st.spec.y_min).max(1e-6);
            let to_scr = |x: f64, y: f64| -> Pos2 {
                pos2(
                    plot_r.left() + ((x - st.spec.x_min) / x_span) as f32 * plot_r.width(),
                    plot_r.top() + ((st.spec.y_max - y) / y_span) as f32 * plot_r.height(),
                )
            };
            if st.spec.y_min <= 0.0 && st.spec.y_max >= 0.0 {
                let y0 = to_scr(0.0, 0.0).y;
                p.line_segment(
                    [pos2(plot_r.left(), y0), pos2(plot_r.right(), y0)],
                    EguiStroke::new(1.0_f32, text_muted().gamma_multiply(0.55)),
                );
            }
            if st.spec.x_min <= 0.0 && st.spec.x_max >= 0.0 {
                let x0 = to_scr(0.0, 0.0).x;
                p.line_segment(
                    [pos2(x0, plot_r.top()), pos2(x0, plot_r.bottom())],
                    EguiStroke::new(1.0_f32, text_muted().gamma_multiply(0.55)),
                );
            }
            let int_bounds = if st.show_integral {
                st.integral_a
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .zip(st.integral_b.trim().parse::<f64>().ok())
            } else {
                None
            };
            let mut info_line = String::new();
            for func in &st.spec.functions {
                if !func.visible {
                    continue;
                }
                if let Ok(curve) = graph_plot::sample_function(
                    &func.expression,
                    st.spec.x_min,
                    st.spec.x_max,
                    st.spec.y_min,
                    st.spec.y_max,
                    220,
                    &st.spec.params,
                    int_bounds,
                ) {
                    let col = func.color.to_egui();
                    for seg in &curve.segments {
                        let pts: Vec<Pos2> = seg.iter().map(|&(x, y)| to_scr(x, y)).collect();
                        p.add(egui::Shape::line(pts, EguiStroke::new(2.0_f32, col)));
                    }
                    for &r in &curve.roots {
                        p.circle_filled(to_scr(r, 0.0), 3.2, col);
                    }
                    if info_line.is_empty() {
                        let area_s = curve
                            .integral_area
                            .map(|v| format!(" · ∫ = {v:.4}"))
                            .unwrap_or_default();
                        info_line = format!(
                            "f'(x) = {} · {} root(s){area_s}",
                            curve.derivative_latex,
                            curve.roots.len()
                        );
                    }
                }
            }
            if !info_line.is_empty() {
                ui.label(RichText::new(info_line).size(11.5).color(text_secondary()));
            }

            ui.add_space(10.0);
            crate::ui::widgets::section_label(
                ui,
                "Pure-Rust Symbolic CAS (Derivative · Integral · Solve)",
            );
            ui.horizontal(|ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut st.cas_input)
                        .desired_width(340.0)
                        .hint_text(crate::i18n::say(
                            "d/dx x^3, integrate(3x^2, x), x^2 - 5x + 6 = 0",
                        )),
                );
                if crate::ui::widgets::tool_chip(ui, "Evaluate CAS", true).clicked() {
                    match cas::run_cas_command(&st.cas_input) {
                        Ok(res) => {
                            st.cas_output = format!("{}: {}", res.operation, res.latex);
                            st.cas_steps = res.steps;
                        }
                        Err(e) => {
                            st.cas_output = crate::i18n::fill("Error: {e}", &[&e]);
                            st.cas_steps.clear();
                        }
                    }
                }
            });
            if !st.cas_output.is_empty() {
                ui.label(
                    RichText::new(&st.cas_output)
                        .size(13.0)
                        .family(semibold_family())
                        .color(accent_ink()),
                );
                for step in &st.cas_steps {
                    ui.label(RichText::new(step).size(11.5).color(text_secondary()));
                }
            }
        },
    );

    if bake_to_page && let Some(doc) = app.active_doc_mut() {
        let p_idx = doc.active_page;
        let shapes = graph_plot::bake_graph_to_shapes(&st.spec, (24.0, 32.0), (140.0, 90.0));
        if let Some(pg) = doc.notebook.pages.get_mut(p_idx) {
            pg.shapes.extend(shapes);
            pg.bump_shape();
            doc.notebook.touch();
            doc.dirty = true;
            app.notify("Baked 2D function graph onto page as vector shapes");
        }
    }

    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_crop_dialog(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_CROP_MODAL);
    let Some(mut st) = ctx.data(|d| d.get_temp::<CropModalState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut apply_req = false;
    let mut reset_req = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "visual_page_crop_sheet",
        "Crop pages",
        "Close",
        480.0,
        410.0,
        |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut st.scope,
                    CropScope::CurrentPage,
                    crate::i18n::say("Current Page"),
                );
                ui.selectable_value(
                    &mut st.scope,
                    CropScope::AllPages,
                    crate::i18n::say("All Pages"),
                );
                ui.selectable_value(&mut st.scope, CropScope::Range, crate::i18n::say("Range"));
                if st.scope == CropScope::Range {
                    ui.add(
                        crate::ui::theme::line_edit(&mut st.range_text)
                            .desired_width(90.0)
                            .hint_text("1-3, 5"),
                    );
                }
            });
            ui.add_space(6.0);
            ui.add(
                egui::Slider::new(&mut st.margins.left, 0.0..=60.0)
                    .text(crate::i18n::say("Left margin (mm)")),
            );
            ui.add(
                egui::Slider::new(&mut st.margins.right, 0.0..=60.0)
                    .text(crate::i18n::say("Right margin (mm)")),
            );
            ui.add(
                egui::Slider::new(&mut st.margins.top, 0.0..=80.0)
                    .text(crate::i18n::say("Top margin (mm)")),
            );
            ui.add(
                egui::Slider::new(&mut st.margins.bottom, 0.0..=80.0)
                    .text(crate::i18n::say("Bottom margin (mm)")),
            );
            ui.add_space(8.0);
            // Live miniature page crop preview with 8 handles
            let (pr, _) = ui.allocate_exact_size(vec2(130.0, 176.0), Sense::hover());
            let p = ui.painter_at(pr);
            p.rect_filled(pr, CornerRadius::same(4), Color32::WHITE);
            p.rect_stroke(
                pr,
                CornerRadius::same(4),
                EguiStroke::new(1.0_f32, border_subtle()),
                egui::StrokeKind::Inside,
            );
            let cr = Rect::from_min_max(
                pos2(
                    (pr.left() + st.margins.left * 0.6).min(pr.right() - 12.0),
                    (pr.top() + st.margins.top * 0.6).min(pr.bottom() - 12.0),
                ),
                pos2(
                    (pr.right() - st.margins.right * 0.6).max(pr.left() + 12.0),
                    (pr.bottom() - st.margins.bottom * 0.6).max(pr.top() + 12.0),
                ),
            );
            p.rect_stroke(
                cr,
                0.0,
                EguiStroke::new(1.5_f32, accent_color()),
                egui::StrokeKind::Inside,
            );
            for hpt in [
                cr.left_top(),
                cr.center_top(),
                cr.right_top(),
                cr.right_center(),
                cr.right_bottom(),
                cr.center_bottom(),
                cr.left_bottom(),
                cr.left_center(),
            ] {
                p.circle_filled(hpt, 3.0, accent_color());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "Apply Crop", true).clicked() {
                    apply_req = true;
                }
                if crate::ui::widgets::tool_chip(ui, "Reset Crop", false).clicked() {
                    reset_req = true;
                }
            });
        },
    );
    if apply_req && let Some(doc) = app.active_doc_mut() {
        let p = doc.active_page;
        let n = apply_crop_to_notebook(&mut doc.notebook, p, st.scope, &st.range_text, st.margins);
        doc.dirty = true;
        app.notify(crate::i18n::fill(
            "Applied non-destructive crop to {n} page(s)",
            &[&n],
        ));
        st.open = false;
    }
    if reset_req && let Some(doc) = app.active_doc_mut() {
        let p = doc.active_page;
        let n = reset_crop_in_notebook(&mut doc.notebook, p, st.scope, &st.range_text);
        doc.dirty = true;
        app.notify(crate::i18n::fill(
            "Reset crop margins on {n} page(s)",
            &[&n],
        ));
        st.open = false;
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_snapshots_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_SNAPSHOTS_MODAL);
    if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let Some(nb_id) = app.active_doc().map(|d| d.notebook.id) else {
        ctx.data_mut(|d| d.insert_temp(id, false));
        return;
    };
    let data_dir = app_data_dir();
    let mut take_now = false;
    let mut restore_id: Option<String> = None;
    let list = snapshots::list_snapshots(&data_dir, nb_id);

    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "notebook_snapshots_sheet",
        "Saved versions",
        "Close",
        520.0,
        420.0,
        |ui| {
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "Capture Snapshot Now", true).clicked() {
                    take_now = true;
                }
                ui.label(
                    RichText::new(crate::i18n::fill(
                        "{} saved revision(s) · SHA-256 deduplicated",
                        &[&list.len()],
                    ))
                    .size(11.5)
                    .color(text_secondary()),
                );
            });
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(290.0)
                .show(ui, |ui| {
                    if list.is_empty() {
                        let text = crate::i18n::say(
                            "Each one keeps the whole notebook as it was at that moment.",
                        );
                        crate::ui::empty::show(
                            ui,
                            IconKind::Clock,
                            crate::i18n::say("No snapshots yet"),
                            text,
                            None,
                        );
                    }
                    for snap in &list {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "Rev {} · {} pages · {} KB ({})",
                                    &[
                                        &snap.revision,
                                        &snap.page_count,
                                        &((snap.size_bytes / 1024).max(1)),
                                        &(snap.created_at.format("%Y-%m-%d %H:%M")),
                                    ],
                                ))
                                .size(12.0),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::ui::widgets::tool_chip(ui, "Restore", false).clicked()
                                    {
                                        restore_id = Some(snap.id.clone());
                                    }
                                },
                            );
                        });
                        ui.separator();
                    }
                });
        },
    );

    if take_now && let Some(doc) = app.active_doc() {
        match snapshots::capture_snapshot(&data_dir, &doc.notebook, &doc.assets, "manual") {
            Ok(Some(_)) => app.notify("Captured deduplicated notebook snapshot"),
            Ok(None) => app.notify("Notebook unchanged since latest snapshot"),
            Err(e) => app.notify(crate::i18n::fill("Snapshot failed: {e}", &[&e])),
        }
    }
    if let Some(sid) = restore_id {
        match snapshots::restore_snapshot(&data_dir, nb_id, &sid) {
            Ok((nb, assets)) => {
                if let Some(doc) = app.active_doc_mut() {
                    doc.notebook = nb;
                    doc.assets = assets;
                    doc.dirty = true;
                    app.notify("Restored notebook revision snapshot");
                }
            }
            Err(e) => app.notify(crate::i18n::fill("Restore failed: {e}", &[&e])),
        }
    }
    if out.done || out.cancel {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

fn show_pdf_tools_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_PDF_TOOLS_MODAL);
    let Some(mut st) = ctx.data(|d| d.get_temp::<PdfToolsState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    // Extract AcroForm fields once per active PDF document
    if let Some(doc) = app.active_doc()
        && st.loaded_doc != Some(doc.notebook.id)
    {
        st.loaded_doc = Some(doc.notebook.id);
        st.fields = doc
            .assets
            .files
            .get("source.pdf")
            .and_then(|b| extract_acroform_fields(b).ok())
            .unwrap_or_default();
        for f in &mut st.fields {
            if let Some(v) = doc.notebook.pdf_form_values.get(&f.name) {
                f.value = v.clone();
            }
        }
    }

    let mut save_forms = false;
    let mut export_encrypted = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "pdf_forms_encrypt_sheet",
        "PDF forms and passwords",
        "Close",
        520.0,
        440.0,
        |ui| {
            crate::ui::widgets::section_label(ui, "Interactive AcroForm Fields");
            if st.fields.is_empty() {
                ui.label(
                    RichText::new(crate::i18n::say(
                        "No interactive AcroForm fields detected on source.pdf.",
                    ))
                    .size(12.0)
                    .color(text_muted()),
                );
            } else {
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for f in &mut st.fields {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&f.name).size(12.0));
                                match f.kind {
                                    PdfFormFieldKind::Checkbox => {
                                        let mut on =
                                            matches!(f.value.as_str(), "Yes" | "On" | "true" | "1");
                                        if ui
                                            .add_enabled(
                                                !f.read_only,
                                                egui::Checkbox::new(&mut on, ""),
                                            )
                                            .changed()
                                        {
                                            f.value = if on {
                                                "Yes".into()
                                            } else {
                                                crate::i18n::say("Off").into()
                                            };
                                        }
                                    }
                                    PdfFormFieldKind::Text | PdfFormFieldKind::Choice => {
                                        ui.add_enabled(
                                            !f.read_only,
                                            crate::ui::theme::line_edit(&mut f.value)
                                                .desired_width(200.0),
                                        );
                                    }
                                }
                            });
                        }
                    });
                if crate::ui::widgets::tool_chip(ui, "Write Form Values to PDF", true).clicked() {
                    save_forms = true;
                }
            }
            ui.add_space(10.0);
            crate::ui::widgets::section_label(ui, "Export with a password");
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Password to open:"));
                ui.add(
                    crate::ui::theme::line_edit(&mut st.password)
                        .password(true)
                        .desired_width(180.0),
                );
                crate::ui::password::meter(ui, &st.password, 180.0);
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Owner password:"))
                    .tip("Lifts the limits below. Leave it empty and nobody can.");
                ui.add(
                    crate::ui::theme::line_edit(&mut st.owner_password)
                        .password(true)
                        .desired_width(180.0)
                        .hint_text("optional"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Readers may:"));
                ui.checkbox(&mut st.allowed.print, crate::i18n::say("Print"));
                ui.checkbox(&mut st.allowed.copy, crate::i18n::say("Copy text"));
                ui.checkbox(&mut st.allowed.change, crate::i18n::say("Change it"));
            });
            ui.label(
                RichText::new(crate::i18n::say("The whole notebook with your notes, encrypted with AES-256. A forgotten password cannot be recovered."))
                    .size(11.5)
                    .color(text_secondary()),
            );
            let ready = !st.password.is_empty()
                || !(st.allowed.print && st.allowed.copy && st.allowed.change);
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "Export…", ready).clicked() && ready {
                    export_encrypted = true;
                }
                if crate::ui::widgets::tool_chip(ui, "Save a copy of the PDF…", false).clicked()
                    && let Some(doc) = app.active_doc()
                    && let Some(raw) = doc.assets.files.get("source.pdf")
                    && let Some(dest) = rfd::FileDialog::new()
                        .add_filter("PDF Document", &["pdf"])
                        .set_file_name(format!("{}_delta.pdf", doc.notebook.title))
                        .save_file()
                {
                    match crate::engine::pdf_io::save_linked_pdf_incremental_checked(
                        &dest,
                        raw,
                        &crate::i18n::fill("NoteTypeSys rev {}", &[&doc.notebook.revision]),
                        None,
                    ) {
                        Ok(rev) => {
                            let short = rev.sha256_hex.get(..12).unwrap_or(&rev.sha256_hex);
                            st.status = crate::i18n::fill(
                                "Saved incremental PDF delta ({} bytes, SHA {short}…)",
                                &[&rev.byte_len, &short],
                            );
                        }
                        Err(e) => {
                            st.status = crate::i18n::fill("Incremental save failed: {e}", &[&e])
                        }
                    }
                }
            });
            if !st.status.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
            }
        },
    );

    if save_forms && let Some(doc) = app.active_doc_mut() {
        for f in &st.fields {
            doc.notebook
                .pdf_form_values
                .insert(f.name.clone(), f.value.clone());
        }
        if let Some(raw) = doc.assets.files.get("source.pdf").cloned()
            && let Ok(updated) = write_acroform_values(&raw, &doc.notebook.pdf_form_values)
        {
            doc.assets.files.insert("source.pdf".to_owned(), updated);
            doc.dirty = true;
            st.status = crate::i18n::say("Saved AcroForm values into source.pdf").to_owned();
        }
    }

    if export_encrypted
        && let Some(doc) = app.active_doc()
        && let Some(dest) = rfd::FileDialog::new()
            .add_filter("PDF Document", &["pdf"])
            .set_file_name(format!("{}_protected.pdf", doc.notebook.title))
            .save_file()
    {
        let pages: Vec<usize> = (0..doc.notebook.pages.len()).collect();
        let base_pdf = crate::engine::pdf_io::export_pdf_layers_to_bytes(
            &doc.notebook,
            &doc.assets,
            &pages,
            Default::default(),
        );
        match base_pdf.and_then(|bytes| {
            let owner = (!st.owner_password.is_empty()).then_some(st.owner_password.as_str());
            protect(&bytes, &st.password, owner, st.allowed)
        }) {
            Ok(enc_bytes) => {
                match crate::engine::atomic_save::write_atomic_checked(&dest, &enc_bytes, None) {
                    Ok(_) => {
                        st.status = crate::i18n::fill(
                            "Exported a PDF with a password to {}",
                            &[&dest.display()],
                        );
                        app.notify(st.status.clone());
                    }
                    Err(e) => st.status = crate::i18n::fill("Write failed: {e}", &[&e]),
                }
            }
            Err(e) => st.status = crate::i18n::fill("Encrypt failed: {e}", &[&e]),
        }
    }

    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_cover_inscription_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_COVER_MODAL);
    if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let Some(doc) = app.active_doc_mut() else {
        ctx.data_mut(|d| d.insert_temp(id, false));
        return;
    };
    let mut insc = doc
        .notebook
        .cover_inscription
        .clone()
        .unwrap_or_else(|| CoverInscription {
            text: doc.notebook.title.clone(),
            ..Default::default()
        });
    let mut changed = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "cover_inscription_sheet",
        "Cover text and symbol",
        "Done",
        460.0,
        360.0,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Title:"));
                if ui
                    .add(crate::ui::theme::line_edit(&mut insc.text).desired_width(260.0))
                    .changed()
                {
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Position:"));
                for pos in ["top", "middle", "bottom"] {
                    if ui.selectable_label(insc.position == pos, pos).clicked() {
                        insc.position = pos.to_owned();
                        changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Size:"));
                for sz in ["small", "medium", "large"] {
                    if ui.selectable_label(insc.size == sz, sz).clicked() {
                        insc.size = sz.to_owned();
                        changed = true;
                    }
                }
            });
            if ui
                .checkbox(
                    &mut insc.backdrop,
                    crate::i18n::say("Pill backdrop behind inscription"),
                )
                .changed()
            {
                changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::say("Symbol:"));
                for sym in ["None", "∑", "⚛", "🧬", "♪", "★", "⚡", "📐", "📚"] {
                    let cur = insc.symbol.as_deref().unwrap_or("None");
                    if ui
                        .selectable_label(cur == sym, crate::i18n::say(sym))
                        .clicked()
                    {
                        insc.symbol = (sym != "None").then(|| sym.to_owned());
                        changed = true;
                    }
                }
            });
        },
    );
    if changed {
        doc.notebook.cover_inscription = Some(insc);
        doc.notebook.touch();
        doc.dirty = true;
    }
    if out.done || out.cancel {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

fn show_toolbar_profiles_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_PROFILES_MODAL);
    let Some(mut st) = ctx.data(|d| d.get_temp::<ProfilesModalState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "toolbar_profiles_sheet",
        "Toolbar profiles",
        "Close",
        520.0,
        430.0,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, p) in st.store.profiles.iter().enumerate() {
                    let active = i == st.store.active_index;
                    if crate::ui::widgets::tool_chip(ui, &p.name, active).clicked() {
                        st.store.active_index = i;
                        let mapped: Vec<u8> = p
                            .tools
                            .iter()
                            .filter_map(|t| match t.as_str() {
                                "pen" => Some(0u8),
                                "eraser" => Some(1),
                                "highlighter" => Some(2),
                                "shapes" => Some(3),
                                "lasso" => Some(4),
                                "elements" => Some(5),
                                "image" => Some(6),
                                "text" => Some(7),
                                "laser" => Some(8),
                                "tape" => Some(9),
                                "sticky" => Some(10),
                                "ruler" => Some(11),
                                "pan" => Some(12),
                                _ => None,
                            })
                            .collect();
                        if !mapped.is_empty() {
                            app.tools.toolbar_order = mapped;
                        }
                        st.status = crate::i18n::fill("Activated toolbar profile `{}`", &[&p.name]);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut st.new_name)
                        .desired_width(180.0)
                        .hint_text(crate::i18n::say("New profile name…")),
                );
                if crate::ui::widgets::tool_chip(ui, "Clone Active", true).clicked() {
                    let name = st.new_name.clone();
                    st.store.clone_active_as(&name);
                    st.new_name.clear();
                }
                let del_idx = st.store.active_index;
                if crate::ui::widgets::tool_chip(ui, "Delete", false).clicked() {
                    st.store.delete_profile(del_idx);
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, "Export JSON", false).clicked()
                    && let Ok(j) = st.store.active().to_json()
                {
                    st.json_buf = j;
                    st.status = crate::i18n::say("Exported active profile to JSON").to_owned();
                }
                if crate::ui::widgets::tool_chip(ui, "Import JSON", false).clicked() {
                    match ToolbarProfile::from_json(&st.json_buf) {
                        Ok(p) => {
                            st.status =
                                crate::i18n::fill("Imported toolbar profile `{}`", &[&p.name]);
                            st.store.profiles.push(p);
                            st.store.active_index = st.store.profiles.len() - 1;
                        }
                        Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
                    }
                }
            });
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut st.json_buf)
                            .code_editor()
                            .desired_width(ui.available_width())
                            .desired_rows(6),
                    );
                });
            if !st.status.is_empty() {
                ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
            }
        },
    );
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_updater_syncd_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_UPDATER_MODAL);
    if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "portable_updater_syncd_sheet",
        "Shortcut and background sync",
        "Close",
        500.0,
        340.0,
        |ui| {
            ui.add_space(8.0);
            if crate::ui::widgets::tool_chip(ui, "Create / Refresh Desktop Shortcut", true)
                .clicked()
            {
                match refresh_desktop_shortcut() {
                    Ok(p) => app.notify(crate::i18n::fill(
                        "Updated Desktop shortcut at {}",
                        &[&p.display()],
                    )),
                    Err(e) => app.notify(e),
                }
            }
            ui.add_space(10.0);
            crate::ui::widgets::section_label(ui, "Background sync");
            ui.label(
                RichText::new(crate::i18n::say("The notesys-syncd program keeps a second copy of your library, for example on a network drive, while this app is closed."))
                    .size(11.5)
                    .color(text_secondary()),
            );
            if crate::ui::widgets::tool_chip(ui, "Copy the command", false).clicked() {
                ui.ctx()
                    .copy_text("notesys-syncd --account personal --interval 15".to_owned());
                app.notify("Copied `notesys-syncd` launch command");
            }
        },
    );
    if out.done || out.cancel {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

/// Interactive Whiteboard Minimap (bottom-right) with draggable viewport indicator + Recenter & Zoom-to-Fit.
fn show_whiteboard_minimap(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    let Some(doc) = app.open_docs.get_mut(app.active_tab) else {
        return;
    };
    if doc.notebook.kind != crate::model::document::DocumentKind::Whiteboard {
        return;
    }
    let Some(page) = doc.notebook.pages.get(doc.active_page) else {
        return;
    };
    let (pw, ph) = page.effective_dimensions_mm();
    let (pw, ph) = (pw.max(100.0), ph.max(100.0));
    let map_w = 172.0_f32;
    let map_h = (map_w * (ph / pw)).clamp(72.0, 128.0);
    let pos = pos2(
        (canvas_rect.right() - map_w - 20.0).max(canvas_rect.left() + 8.0),
        (canvas_rect.bottom() - map_h - 68.0).max(canvas_rect.top() + 54.0),
    );
    egui::Area::new(Id::unique("whiteboard_interactive_minimap"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain_to(ctx.content_rect().shrink(8.0))
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                12,
                crate::ui::surfaces::Elevation::Pill,
                Margin::same(4),
                |ui| {
                    ui.set_width(map_w);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::say("Minimap"))
                                .size(10.5)
                                .color(text_muted()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(crate::i18n::say("Fit"))
                                .tip("Zoom to fit whiteboard")
                                .clicked()
                            {
                                doc.zoom = 0.55;
                                doc.pan_x = 0.0;
                                doc.pan_y = 0.0;
                            }
                            if ui
                                .small_button(crate::i18n::say("Center"))
                                .tip("Recenter whiteboard")
                                .clicked()
                            {
                                doc.pan_x = 0.0;
                                doc.pan_y = 0.0;
                            }
                        });
                    });
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(map_w, map_h), Sense::click_and_drag());
                    let p = ui.painter_at(r);
                    p.rect_filled(r, CornerRadius::same(4), page.theme.bg_color().to_egui());
                    p.rect_stroke(
                        r,
                        CornerRadius::same(4),
                        EguiStroke::new(1.0_f32, border_subtle()),
                        egui::StrokeKind::Inside,
                    );
                    let sx = r.width() / pw;
                    let sy = r.height() / ph;
                    for s in page.strokes.iter().take(400) {
                        if s.aabb.is_valid() {
                            let sr = Rect::from_min_max(
                                pos2(r.left() + s.aabb.min_x * sx, r.top() + s.aabb.min_y * sy),
                                pos2(r.left() + s.aabb.max_x * sx, r.top() + s.aabb.max_y * sy),
                            );
                            p.rect_filled(sr.expand(0.6), 0.5, s.color.to_egui());
                        }
                    }
                    // Viewport indicator box
                    let z = doc.zoom.clamp(0.2, 6.0);
                    let vw = (r.width() / (z * 2.2)).clamp(18.0, r.width());
                    let vh = (r.height() / (z * 2.2)).clamp(14.0, r.height());
                    let cx = (r.center().x - doc.pan_x * 0.04)
                        .clamp(r.left() + vw * 0.5, r.right() - vw * 0.5);
                    let cy = (r.center().y - doc.pan_y * 0.04)
                        .clamp(r.top() + vh * 0.5, r.bottom() - vh * 0.5);
                    let vr = Rect::from_center_size(pos2(cx, cy), vec2(vw, vh));
                    p.rect_filled(vr, 2.0, accent_color().gamma_multiply(0.18));
                    p.rect_stroke(
                        vr,
                        2.0,
                        EguiStroke::new(1.5_f32, accent_color()),
                        egui::StrokeKind::Inside,
                    );
                    if (resp.clicked() || resp.dragged())
                        && let Some(pt) = resp.interact_pointer_pos()
                    {
                        doc.pan_x = -(pt.x - r.center().x) / 0.04;
                        doc.pan_y = -(pt.y - r.center().y) / 0.04;
                    }
                },
            );
        });
}

#[derive(Clone)]
struct TimeKeeperState {
    open: bool,
    running: bool,
    study_mins: u32,
    break_mins: u32,
    in_break: bool,
    remaining_secs: f64,
    last_t: f64,
    goal: String,
}

impl Default for TimeKeeperState {
    fn default() -> Self {
        Self {
            open: false,
            running: false,
            study_mins: 25,
            break_mins: 5,
            in_break: false,
            remaining_secs: 25.0 * 60.0,
            last_t: 0.0,
            goal: crate::i18n::say("Complete chapter exercises").to_owned(),
        }
    }
}

pub fn toggle_time_keeper(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<TimeKeeperState>(Id::unique("power_time_keeper_state"))
            .unwrap_or_default();
        st.open = !st.open;
        d.insert_temp(Id::unique("power_time_keeper_state"), st);
    });
}

/// On-screen Time Keeper & Study Session Timer pill (study/break durations + session goal).
fn show_time_keeper_pill(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    let id = Id::unique("power_time_keeper_state");
    let Some(mut st) = ctx.data(|d| d.get_temp::<TimeKeeperState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let now = ctx.input(|i| i.time);
    if st.running {
        if st.last_t > 0.0 {
            let dt = (now - st.last_t).clamp(0.0, 1.0);
            st.remaining_secs = (st.remaining_secs - dt).max(0.0);
            if st.remaining_secs <= 0.0 {
                st.in_break = !st.in_break;
                st.remaining_secs = (if st.in_break {
                    st.break_mins
                } else {
                    st.study_mins
                }) as f64
                    * 60.0;
                app.notify(if st.in_break {
                    crate::i18n::say("Study block complete — time for a break!")
                } else {
                    crate::i18n::say("Break finished — back to your study goal!")
                });
            }
        }
        st.last_t = now;
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    } else {
        st.last_t = 0.0;
    }

    let rem = st.remaining_secs.ceil() as u64;
    let mm = rem / 60;
    let ss = rem % 60;
    egui::Area::new(Id::unique("power_time_keeper_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(canvas_rect.right() - 256.0, canvas_rect.top() + 56.0))
        .constrain_to(ctx.content_rect().shrink(8.0))
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                14,
                crate::ui::surfaces::Elevation::Popover,
                Margin::same(8),
                |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        let phase = if st.in_break {
                            crate::i18n::say("Break")
                        } else {
                            crate::i18n::say("Study Session")
                        };
                        ui.label(
                            RichText::new(format!("{phase} · {mm:02}:{ss:02}"))
                                .size(13.0)
                                .family(semibold_family())
                                .color(if st.in_break {
                                    status_success()
                                } else {
                                    accent_color()
                                }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if dark_icon_button(
                                ui,
                                IconKind::Close,
                                false,
                                crate::i18n::say("Close Time Keeper"),
                                20.0,
                            )
                            .clicked()
                            {
                                st.open = false;
                            }
                        });
                    });
                    ui.add(
                        crate::ui::theme::line_edit(&mut st.goal)
                            .desired_width(232.0)
                            .hint_text(crate::i18n::say("Session goal…")),
                    );
                    ui.horizontal(|ui| {
                        if crate::ui::widgets::tool_chip(
                            ui,
                            if st.running {
                                crate::i18n::say("Pause")
                            } else {
                                "Start"
                            },
                            st.running,
                        )
                        .clicked()
                        {
                            st.running = !st.running;
                        }
                        if crate::ui::widgets::tool_chip(ui, "Reset", false).clicked() {
                            st.running = false;
                            st.in_break = false;
                            st.remaining_secs = st.study_mins as f64 * 60.0;
                        }
                        ui.add(
                            egui::DragValue::new(&mut st.study_mins)
                                .range(5..=120)
                                .suffix("m"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut st.break_mins)
                                .range(1..=30)
                                .suffix("m"),
                        );
                    });
                },
            );
        });
    ctx.data_mut(|d| d.insert_temp(id, st));
}

/// Hidden presenter-only notes & mirror-mode switcher shown on the main display while presenting.
fn show_presenter_controls_drawer(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    if !app.split_ui.presentation_mode {
        return;
    }
    egui::Area::new(Id::unique("presenter_private_notes_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(
            canvas_rect.left() + 14.0,
            (canvas_rect.bottom() - 186.0).max(60.0),
        ))
        .constrain_to(ctx.content_rect().shrink(8.0))
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                14,
                crate::ui::surfaces::Elevation::Popover,
                Margin::same(8),
                |ui| {
                    ui.set_width(300.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::say(
                                "Presenter Notes (Hidden from Audience)",
                            ))
                            .size(11.5)
                            .family(semibold_family())
                            .color(text_primary()),
                        );
                    });
                    ui.horizontal(|ui| {
                        for (idx, lbl) in [
                            (0u8, crate::i18n::say("Full Page")),
                            (1, crate::i18n::say("Presenter View")),
                            (2, crate::i18n::say("Entire Screen")),
                        ] {
                            if crate::ui::widgets::tool_chip(
                                ui,
                                lbl,
                                app.split_ui.presentation_style % 3 == idx,
                            )
                            .clicked()
                            {
                                app.split_ui.presentation_style = idx;
                            }
                        }
                    });
                    ui.add(
                        egui::TextEdit::multiline(&mut app.split_ui.presenter_notes)
                            .desired_rows(4)
                            .desired_width(290.0)
                            .hint_text(crate::i18n::say("Speaker cues & hidden talking points…")),
                    );
                },
            );
        });
}
