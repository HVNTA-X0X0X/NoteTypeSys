//! Active pen/eraser/shape tool configuration, zoom window, and precision instruments.

use super::types::{ActiveTool, BrushChoice, DEFAULT_TOOLBAR_ORDER, LaserMode, PenCursorStyle};
use crate::engine::eraser::EraserMode;
use crate::model::ink::{PenTool, RgbaColor, ShapeKind, StrokeSample};
use std::time::Instant;
use uuid::Uuid;

/// A curve whose points are being clicked onto a page.
#[derive(Debug, Clone, PartialEq)]
pub struct SplineDraft {
    pub page_id: uuid::Uuid,
    pub points: Vec<(f32, f32)>,
}

/// Persistent tool configuration matching the spec's 3 quick-color slots, 3 mm width presets, etc.
#[derive(Debug, Clone)]
pub struct ToolConfig {
    pub active_tool: ActiveTool,
    pub previous_pen_tool: ActiveTool,
    /// Set when circle-to-select (or the pen's Smart Lasso button) switched to the Lasso tool: the
    /// tool to go back to once the selection has been moved and let go of, or dropped.
    pub lasso_return: Option<ActiveTool>,
    /// The Procreate pen is selected (it draws with `procreate_brush` through the pencil engine).
    pub procreate_pen: bool,
    /// The imported brush the Procreate pen draws with.
    pub procreate_brush: Option<Uuid>,
    /// Tool in use before the current one, and the tool seen last frame (for Toggle Last Tool).
    pub last_tool: ActiveTool,
    pub tool_seen: ActiveTool,

    // Pen settings
    pub pen_profile: PenTool,
    pub pen_cursor_style: PenCursorStyle,
    pub calligraphy_angle_deg: f32,
    /// Which stamp brush the Pencil tool draws with: a built-in grade or an imported Procreate brush.
    pub brush_choice: BrushChoice,
    pub pen_colors: [RgbaColor; 5],
    pub pen_color_idx: usize,
    pub pen_widths_mm: [f32; 3],
    pub pen_width_idx: usize,
    pub pen_stabilization: f32,
    /// Control points of the Custom pressure curve: [x1, y1, x2, y2].
    pub pressure_bezier: [f32; 4],
    /// 0..=1: how strongly pen tilt shapes strokes (applied when the stroke is captured).
    pub tilt_sensitivity: f32,
    pub draw_and_hold: bool,
    pub circle_to_lasso: bool,
    pub hold_snap_ms: u64,

    // Highlighter settings
    pub hl_colors: [RgbaColor; 5],
    pub hl_color_idx: usize,
    pub hl_widths_mm: [f32; 3],
    pub hl_width_idx: usize,
    pub hl_straight_line: bool,
    pub hl_stabilization: f32,

    // Eraser settings
    pub eraser_mode: EraserMode,
    pub eraser_sizes_mm: [f32; 3],
    pub eraser_size_idx: usize,
    pub eraser_auto_deselect: bool,

    // Shapes settings
    pub shape_kind: ShapeKind,
    pub shape_fill: bool,
    /// Points of the curve being placed click by click.
    pub spline: Option<SplineDraft>,
    /// How new flowchart connectors are routed and which ends get an arrowhead (0 none, 1 end, 2 both).
    pub connector_route: crate::model::connectors::Route,
    pub connector_heads: u8,
    /// Write `=` after a handwritten expression and the answer appears next to it.
    pub math_inline: bool,

    // Tape settings
    pub tape_color: RgbaColor,
    pub tape_width_mm: f32,
    pub tape_straight: bool,

    // Sticky note color
    pub sticky_color: RgbaColor,

    // Text box defaults
    pub text_font_size: f32,
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_underline: bool,

    // Laser pointer
    pub laser_mode: LaserMode,
    pub laser_color: RgbaColor,
    pub laser_style: crate::model::settings::LaserStyle,
    pub laser_fade_secs: f32,

    // Input separation / Palm rejection
    pub strict_palm_rejection: bool,
    /// Replace slides / scale / overshoot with short fades.
    pub reduce_motion: bool,
    /// Lightweight / Low-Power mode for older or low-RAM laptops.
    pub low_power: bool,
    pub welcomed: bool,
    /// Letters deleted while writing turn to dust.
    pub typing_dust: bool,
    pub vim_keys: bool,
    /// 0 = follow the system, 1 = light, 2 = dark.
    pub theme_mode: u8,
    /// In dark mode, also draw white pages dark (off by default: pages stay paper-white).
    /// Lasso selects a rectangle instead of a freehand loop.
    pub lasso_rect: bool,
    /// Easter egg (Konami code): every new stroke takes the next hue.
    pub rainbow_ink: bool,
    pub rainbow_hue: f32,
    pub konami_progress: usize,
    /// Interface size (Dynamic-Type style): scales text and layout together.
    pub ui_scale: f32,
    /// Window material (see ui::mica): backdrop kind and tint.
    pub backdrop: u8,
    pub mica_tint: f32,
    /// Handwriting clean-up level applied when a stroke is committed.
    pub ink_smoothing: crate::engine::smoothing::SmoothLevel,
    pub pressure_curve: crate::engine::input::PressureCurve,
    pub pressure_enabled: bool,
    /// Seconds after stylus activity during which finger contacts count as a palm.
    pub palm_window_s: f32,
    /// Palm rejection sensitivity: 0 low, 1 medium, 2 high (GoodNotes-style).
    pub palm_sensitivity: u8,
    /// Writing hand posture for directional tilt-aware palm-cone rejection.
    pub writing_hand: crate::engine::pen_types::WritingHand,
    /// One finger scrolls the page.
    pub finger_pans: bool,
    /// Two-finger tap = undo, three-finger tap = redo.
    pub tap_gestures: bool,

    // Custom hex input
    pub hex_input: String,
    pub show_pen_popover: bool,
    /// Snap and show alignment guides while moving objects.
    pub align_objects: bool,
    pub show_color_popover: bool,
    pub read_only: bool,
    pub lasso_filter: crate::engine::lasso::LassoFilter,
    pub show_page_number: bool,
    pub undo_redo_right: bool,
    pub accent_color: [u8; 3],
    pub vibrancy: f32,
    pub ui_font: Option<String>,
    pub writing_feel: crate::engine::smoothing_core::WritingFeel,
    /// UI display language (`None` = automatically detect OS system language).
    pub app_language: Option<String>,
    pub recognition_language: String,
    pub index_handwriting: bool,
    pub update_by_itself: bool,
    pub start_with: crate::prefs::StartWith,
    pub date_style: crate::i18n::when::DateStyle,
    pub time_style: crate::i18n::when::TimeStyle,
    pub pull_to_add_page: bool,
    pub show_hover_preview: bool,
    pub default_scroll_horizontal: bool,
    pub zoom_auto_advance: bool,
    pub auto_open_imported: bool,
    pub open_docs_as_tabs: bool,
    pub page_color_mode: crate::model::settings::PageColorMode,
    pub show_annotations: bool,
    pub toolbar_order: Vec<u8>,
    pub toolbar_hidden: Vec<u8>,
    pub erase_filter: crate::engine::eraser::EraseFilter,
    pub pen_dash: crate::model::ink::DashStyle,
    /// Fill the area a pen line encloses, at this opacity.
    pub pen_fill: bool,
    pub pen_fill_alpha: u8,
    pub pen_tip_sharpness: f32,
    pub pen_tip_flatness: f32,
    pub tape_pattern: crate::model::ink::TapePattern,
    pub non_sticky_insert_tools: bool,
    pub pin_text_tool: bool,
    pub allow_pinch_zoom: bool,
    pub canvas_focus_mode: bool,
    pub ink_fill_enabled: bool,
    pub note_replay_progressive: bool,
}

impl Default for ToolConfig {
    fn default() -> Self {
        Self {
            active_tool: ActiveTool::Pen,
            previous_pen_tool: ActiveTool::Pen,
            lasso_return: None,
            procreate_pen: false,
            procreate_brush: None,
            last_tool: ActiveTool::Eraser,
            tool_seen: ActiveTool::Pen,
            pen_profile: PenTool::FountainPen,
            pen_cursor_style: PenCursorStyle::Circle,
            calligraphy_angle_deg: 45.0,
            brush_choice: BrushChoice::default(),
            pen_colors: [
                RgbaColor::rgb(18, 18, 22),
                RgbaColor::rgb(0, 112, 255),
                RgbaColor::rgb(255, 36, 36),
                RgbaColor::rgb(0, 180, 70),
                RgbaColor::rgb(150, 50, 255),
            ],
            pen_color_idx: 0,
            pen_widths_mm: [0.35, 0.65, 1.20],
            pen_width_idx: 1,
            pen_stabilization: 0.28,
            tilt_sensitivity: 1.0,
            pressure_bezier: crate::engine::pen::DEFAULT_BEZIER,
            draw_and_hold: true,
            circle_to_lasso: true,
            hold_snap_ms: 400,

            hl_colors: [
                RgbaColor::new(255, 224, 0, 110),
                RgbaColor::new(40, 238, 100, 100),
                RgbaColor::new(0, 190, 255, 100),
                RgbaColor::new(255, 70, 160, 100),
                RgbaColor::new(255, 140, 0, 100),
            ],
            hl_color_idx: 0,
            hl_widths_mm: [3.2, 5.5, 8.5],
            hl_width_idx: 1,
            hl_straight_line: true,
            hl_stabilization: 0.72,

            eraser_mode: EraserMode::Precision,
            eraser_sizes_mm: [3.0, 6.5, 14.0],
            eraser_size_idx: 1,
            eraser_auto_deselect: false,

            shape_kind: ShapeKind::Rectangle,
            shape_fill: false,
            spline: None,
            connector_route: crate::model::connectors::Route::Elbow,
            connector_heads: 1,
            math_inline: true,

            tape_color: RgbaColor::rgb(245, 212, 92),
            tape_width_mm: 7.5,
            tape_straight: true,

            sticky_color: RgbaColor::rgb(255, 238, 130),

            text_font_size: 13.0,
            text_bold: false,
            text_italic: false,
            text_underline: false,

            laser_mode: LaserMode::Ribbon,
            laser_color: RgbaColor::rgb(255, 32, 56),
            laser_style: crate::model::settings::LaserStyle::Standard,
            laser_fade_secs: 1.5,

            strict_palm_rejection: true,
            reduce_motion: crate::ui::motion::os_prefers_reduced_motion(),
            low_power: crate::perf::detect_low_power_default(),
            welcomed: false,
            typing_dust: true,
            vim_keys: false,
            lasso_rect: true,
            theme_mode: 0,
            rainbow_ink: false,
            rainbow_hue: 0.0,
            konami_progress: 0,
            ui_scale: 1.0,
            backdrop: 2,
            mica_tint: 1.0,
            ink_smoothing: crate::engine::smoothing::SmoothLevel::Medium,
            pressure_curve: crate::engine::input::PressureCurve::Linear,
            pressure_enabled: true,
            palm_window_s: 0.65,
            palm_sensitivity: 1,
            writing_hand: crate::engine::pen_types::WritingHand::Right,
            finger_pans: true,
            tap_gestures: true,
            read_only: false,
            lasso_filter: crate::engine::lasso::LassoFilter::all(),
            show_page_number: true,
            undo_redo_right: false,
            accent_color: [0, 122, 255],
            vibrancy: 1.0,
            ui_font: None,
            writing_feel: Default::default(),
            app_language: None,
            recognition_language: crate::i18n::say("Auto Detect").to_string(),
            index_handwriting: true,
            update_by_itself: true,
            start_with: crate::prefs::StartWith::default(),
            date_style: Default::default(),
            time_style: Default::default(),
            pull_to_add_page: true,
            show_hover_preview: true,
            default_scroll_horizontal: false,
            zoom_auto_advance: true,
            auto_open_imported: true,
            open_docs_as_tabs: true,
            page_color_mode: crate::model::settings::PageColorMode::Normal,
            show_annotations: true,
            toolbar_order: DEFAULT_TOOLBAR_ORDER.to_vec(),
            toolbar_hidden: vec![9], // Tape: reachable from Accessories, like GPUI's toolbar

            hex_input: "#1E7DF5".into(),
            show_pen_popover: false,
            align_objects: false,
            show_color_popover: false,
            erase_filter: crate::engine::eraser::EraseFilter::default(),
            pen_dash: crate::model::ink::DashStyle::Solid,
            pen_fill: false,
            pen_fill_alpha: 90,
            pen_tip_sharpness: 0.35,
            pen_tip_flatness: 0.25,
            tape_pattern: crate::model::ink::TapePattern::Solid,
            non_sticky_insert_tools: false,
            pin_text_tool: false,
            allow_pinch_zoom: true,
            canvas_focus_mode: false,
            ink_fill_enabled: true,
            note_replay_progressive: true,
        }
    }
}

impl ToolConfig {
    pub fn active_pen_color(&self) -> RgbaColor {
        self.pen_colors
            .get(self.pen_color_idx)
            .or_else(|| self.pen_colors.last())
            .copied()
            .unwrap_or_else(|| RgbaColor::rgb(28, 30, 36))
    }

    pub fn active_pen_width(&self) -> f32 {
        self.pen_widths_mm[self.pen_width_idx.min(2)]
    }

    pub fn active_hl_color(&self) -> RgbaColor {
        self.hl_colors
            .get(self.hl_color_idx)
            .or_else(|| self.hl_colors.last())
            .copied()
            .unwrap_or_else(|| RgbaColor::new(255, 232, 66, 115))
    }

    pub fn active_hl_width(&self) -> f32 {
        self.hl_widths_mm[self.hl_width_idx.min(2)]
    }

    pub fn active_eraser_radius(&self) -> f32 {
        self.eraser_sizes_mm[self.eraser_size_idx.min(2)] * 0.5
    }
}

/// Docked Zoom Window (Precision Writing Box) state.
#[derive(Debug, Clone)]
pub struct ZoomWindowState {
    pub open: bool,
    pub page_index: usize,
    /// Top-left anchor of the magnified strip in page-space mm
    pub box_x_mm: f32,
    pub box_y_mm: f32,
    pub box_w_mm: f32,
    pub box_h_mm: f32,
    /// Magnification multiplier (2.5x to 4.0x)
    pub magnification: f32,
    /// Becomes true when user writes near the right edge, revealing the left-side auto-advance zone
    pub show_auto_advance_zone: bool,
}

impl Default for ZoomWindowState {
    fn default() -> Self {
        Self {
            open: false,
            page_index: 0,
            box_x_mm: 16.0,
            box_y_mm: 28.0,
            box_w_mm: 86.0,
            box_h_mm: 30.0,
            magnification: 3.0,
            show_auto_advance_zone: false,
        }
    }
}

/// Interactive on-canvas straightedge ruler.
#[derive(Debug, Clone)]
pub struct RulerState {
    pub visible: bool,
    pub center_mm: (f32, f32),
    pub angle_deg: f32,
    pub length_mm: f32,
}

impl Default for RulerState {
    fn default() -> Self {
        Self {
            visible: false,
            center_mm: (105.0, 120.0),
            angle_deg: 0.0,
            length_mm: 150.0,
        }
    }
}

/// Interactive circular 360-degree drafting protractor overlay.
#[derive(Debug, Clone)]
pub struct ProtractorState {
    pub visible: bool,
    pub center_mm: (f32, f32),
    pub radius_mm: f32,
    pub zero_angle_deg: f32,
    pub measure_angle_deg: Option<f32>,
}

impl Default for ProtractorState {
    fn default() -> Self {
        Self {
            visible: false,
            center_mm: (105.0, 125.0),
            radius_mm: 46.0,
            zero_angle_deg: 0.0,
            measure_angle_deg: Some(45.0),
        }
    }
}

/// Live in-progress stroke / shape / lasso / tape capture state.
#[derive(Debug, Clone)]
pub struct ActiveStrokeCapture {
    pub page_index: usize,
    pub samples: Vec<StrokeSample>,
    pub started_at: Instant,
    pub last_moved_at: Instant,
    pub last_moved_pos: (f32, f32),
    pub snapped_shape: Option<crate::model::ink::VectorShape>,
    pub from_zoom_window: bool,
    pub feel: crate::engine::smoothing_core::FeelState,
}

/// Laser pointer fading ribbon point.
#[derive(Debug, Clone, Copy)]
pub struct LaserPoint {
    pub page_index: usize,
    pub x_mm: f32,
    pub y_mm: f32,
    pub time: Instant,
    /// First point of a new stroke: the ribbon does not join it to the previous one.
    pub new_stroke: bool,
}

impl ToolConfig {
    /// Stamp the selected brush onto a stroke drawn with the Pencil tool.
    pub fn apply_brush(&self, stroke: &mut crate::model::ink::Stroke) {
        if stroke.tool != PenTool::Pencil {
            return;
        }
        // The Procreate pen draws with its brush; a brush deleted from the library falls back to HB
        // instead of vanishing.
        if self.procreate_pen
            && let Some(id) = self
                .procreate_brush
                .filter(|id| crate::model::brushes::contains(*id))
        {
            stroke.brush = Some(id);
            return;
        }
        let BrushChoice::Builtin(g) = self.brush_choice;
        stroke.pencil_grade = g;
    }
}
