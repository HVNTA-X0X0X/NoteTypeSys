use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Ui, Vec2};

use super::motion;
use super::theme::*;

/// Crisp custom-drawn vector icon kinds so Windows never falls back to missing emoji glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Home,
    Sidebar,
    Search,
    Sparkles,
    Undo,
    Redo,
    Lasso,
    Pen,
    FountainNib,
    BallpointNib,
    BrushNib,
    PencilNib,
    Highlighter,
    Eraser,
    Tape,
    /// Accessories menu (audio, ruler, zoom window).
    Accessories,
    Shapes,
    TextBox,
    Elements,
    StickyNote,
    Image,
    Laser,
    Ruler,
    Mic,
    ZoomBox,
    AddPage,
    Export,
    MoreDots,
    Present,
    SplitView,
    Folder,
    Star,
    StarFilled,
    Trash,
    Flashcards,
    Gear,
    Grid,
    List,
    Close,
    Plus,
    Bookmark,
    BookmarkFilled,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Minus,
    Check,
    Stop,
    Record,
    Play,
    Pause,
    Copy,
    Paste,
    Rotate,
    Hand,
    Swap,
    Palette,
    Radial,
    FinelinerNib,
    CalligraphyNib,
    /// The Procreate pen (imported brushes).
    ProcreateNib,
    Sun,
    Moon,
    Duplicate,
    Cut,
    ScaleUp,
    ScaleDown,
    FrontLayer,
    BackLayer,
    Table,
    Footnote,
    HeaderFooter,
    AlignGuides,
    NumberList,
    CheckList,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    IndentIn,
    IndentOut,
    Diamond,
    Connector,
    Calendar,
    Clock,
    ReadOnly,
    Filter,
    Bell,
    Print,
    People,
    Mirror,
    Cloud,
    Page,
    Camera,
    Import,
    Speaker,
    Translate,
    Airplane,
    Rocket,
    SparkleWand,
    Coffee,
    Compass,
    Globe,
    GraphNetwork,
    DatabaseGrid,
    InfiniteCanvas,
    Terminal,
    Lightbulb,
    Flame,
    MusicNote,
    Headphones,
    PaletteFun,
    Ticket,
    Seat,
    Trophy,
    Magnet,
    Rainbow,
}

impl IconKind {
    /// The name of its drawing in `assets/icons`.
    pub const fn slug(self) -> &'static str {
        use IconKind as I;
        match self {
            I::Home => "home",
            I::Sidebar => "sidebar",
            I::Search => "search",
            I::Sparkles => "sparkles",
            I::Undo => "undo",
            I::Redo => "redo",
            I::Lasso => "lasso",
            I::Pen => "pen",
            I::FountainNib => "fountain-nib",
            I::BallpointNib => "ballpoint-nib",
            I::BrushNib => "brush-nib",
            I::PencilNib => "pencil-nib",
            I::Highlighter => "highlighter",
            I::Eraser => "eraser",
            I::Tape => "tape",
            I::Accessories => "accessories",
            I::Shapes => "shapes",
            I::TextBox => "text-box",
            I::Elements => "elements",
            I::StickyNote => "sticky-note",
            I::Image => "image",
            I::Laser => "laser",
            I::Ruler => "ruler",
            I::Mic => "mic",
            I::ZoomBox => "zoom-box",
            I::AddPage => "add-page",
            I::Export => "export",
            I::MoreDots => "more-dots",
            I::Present => "present",
            I::SplitView => "split-view",
            I::Folder => "folder",
            I::Star => "star",
            I::StarFilled => "star-filled",
            I::Trash => "trash",
            I::Flashcards => "flashcards",
            I::Gear => "gear",
            I::Grid => "grid",
            I::List => "list",
            I::Close => "close",
            I::Plus => "plus",
            I::Bookmark => "bookmark",
            I::BookmarkFilled => "bookmark-filled",
            I::ChevronLeft => "chevron-left",
            I::ChevronRight => "chevron-right",
            I::ChevronUp => "chevron-up",
            I::ChevronDown => "chevron-down",
            I::Minus => "minus",
            I::Check => "check",
            I::Stop => "stop",
            I::Record => "record",
            I::Play => "play",
            I::Pause => "pause",
            I::Copy => "copy",
            I::Paste => "paste",
            I::Rotate => "rotate",
            I::Hand => "hand",
            I::Swap => "swap",
            I::Palette => "palette",
            I::FinelinerNib => "fineliner-nib",
            I::CalligraphyNib => "calligraphy-nib",
            I::ProcreateNib => "procreate-nib",
            I::Sun => "sun",
            I::Moon => "moon",
            I::Cut => "cut",
            I::ScaleUp => "scale-up",
            I::ScaleDown => "scale-down",
            I::Table => "table",
            I::AlignGuides => "align-guides",
            I::AlignLeft => "align-left",
            I::AlignCenter => "align-center",
            I::AlignRight => "align-right",
            I::AlignJustify => "align-justify",
            I::IndentIn => "indent-in",
            I::IndentOut => "indent-out",
            I::NumberList => "number-list",
            I::CheckList => "check-list",
            I::Duplicate => "duplicate",
            I::FrontLayer => "front-layer",
            I::BackLayer => "back-layer",
            I::Footnote => "footnote",
            I::HeaderFooter => "header-footer",
            I::Radial => "radial",
            I::Diamond => "diamond",
            I::Connector => "connector",
            I::Calendar => "calendar",
            I::Clock => "clock",
            I::ReadOnly => "read-only",
            I::Filter => "filter",
            I::Bell => "bell",
            I::Print => "print",
            I::People => "people",
            I::Mirror => "mirror",
            I::Cloud => "cloud",
            I::Page => "page",
            I::Camera => "camera",
            I::Import => "import",
            I::Speaker => "speaker",
            I::Translate => "translate",
            I::Airplane => "airplane",
            I::Rocket => "rocket",
            I::SparkleWand => "sparkle-wand",
            I::Coffee => "coffee",
            I::Compass => "compass",
            I::Globe => "globe",
            I::GraphNetwork => "graph-network",
            I::DatabaseGrid => "database-grid",
            I::InfiniteCanvas => "infinite-canvas",
            I::Terminal => "terminal",
            I::Lightbulb => "lightbulb",
            I::Flame => "flame",
            I::MusicNote => "music-note",
            I::Headphones => "headphones",
            I::PaletteFun => "palette-fun",
            I::Ticket => "ticket",
            I::Seat => "seat",
            I::Trophy => "trophy",
            I::Magnet => "magnet",
            I::Rainbow => "rainbow",
        }
    }

    /// Every icon, for the gallery and the drawing smoke test.
    pub const ALL: &'static [IconKind] = {
        use IconKind::*;
        &[
            Home,
            Sidebar,
            Search,
            Sparkles,
            Undo,
            Redo,
            Lasso,
            Pen,
            FountainNib,
            BallpointNib,
            BrushNib,
            PencilNib,
            Highlighter,
            Eraser,
            Tape,
            Accessories,
            Shapes,
            TextBox,
            Elements,
            StickyNote,
            Image,
            Laser,
            Ruler,
            Mic,
            ZoomBox,
            AddPage,
            Export,
            MoreDots,
            Present,
            SplitView,
            Folder,
            Star,
            StarFilled,
            Trash,
            Flashcards,
            Gear,
            Grid,
            List,
            Close,
            Plus,
            Bookmark,
            BookmarkFilled,
            ChevronLeft,
            ChevronRight,
            ChevronUp,
            ChevronDown,
            Minus,
            Check,
            Stop,
            Record,
            Play,
            Pause,
            Copy,
            Paste,
            Rotate,
            Hand,
            Swap,
            Palette,
            Radial,
            FinelinerNib,
            CalligraphyNib,
            ProcreateNib,
            Sun,
            Moon,
            Duplicate,
            Cut,
            ScaleUp,
            ScaleDown,
            FrontLayer,
            BackLayer,
            Table,
            Footnote,
            HeaderFooter,
            AlignGuides,
            NumberList,
            CheckList,
            AlignLeft,
            AlignCenter,
            AlignRight,
            AlignJustify,
            IndentIn,
            IndentOut,
            Diamond,
            Connector,
            Calendar,
            Clock,
            ReadOnly,
            Filter,
            Bell,
            Print,
            People,
            Mirror,
            Cloud,
            Page,
            Camera,
            Import,
            Speaker,
            Translate,
            Airplane,
            Rocket,
            SparkleWand,
            Coffee,
            Compass,
            Globe,
            GraphNetwork,
            DatabaseGrid,
            InfiniteCanvas,
            Terminal,
            Lightbulb,
            Flame,
            MusicNote,
            Headphones,
            PaletteFun,
            Ticket,
            Seat,
            Trophy,
            Magnet,
            Rainbow,
        ]
    };
}

struct ButtonLook {
    radius: u8,
    active_fill: Color32,
    hover_fill: Color32,
    fg: Color32,
    fg_active: Color32,
}

/// Shared icon-button core. Feedback rules (docs/MOTION.md):
///  * the pressed state shows on pointer-DOWN, not on release, and shrinks the icon to 0.96;
///  * hover / active fills fade with a short ease (never ease-in) and retarget mid-flight;
///  * hover is gated off while the user is on touch/pen (no phantom hovers);
///  * each allocated control owns its hit area, including on touch devices.
fn icon_button(
    ui: &mut Ui,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
    look: ButtonLook,
) -> Response {
    let ctx = ui.ctx().clone();
    let touch = motion::touch(&ctx);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let id = resp.id;
        let hovered = resp.hovered() && !touch;
        if hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let pressed = resp.is_pointer_button_down_on();
        let hov = motion::tween(
            &ctx,
            id.with("hov"),
            hovered as u8 as f32,
            0.12,
            motion::EASE,
        );
        let act = motion::tween(
            &ctx,
            id.with("act"),
            active as u8 as f32,
            0.10,
            motion::EASE_OUT,
        );
        // press: instant in, quick ease-out back
        let prs = motion::tween_move(
            &ctx,
            id.with("prs"),
            pressed as u8 as f32,
            if pressed { 0.08 } else { 0.16 },
            motion::EASE_OUT,
        );
        let painter = ui.painter();
        // A focus ring lies around the shape that is really there.
        let radius = f32::from(look.radius).min(size * 0.5);
        let r = radius;
        if hov > 0.01 && act < 0.99 {
            painter.rect_filled(rect, r, look.hover_fill.gamma_multiply(hov * (1.0 - act)));
        }
        if act > 0.01 {
            painter.rect_filled(rect, r, look.active_fill.gamma_multiply(act));
        }
        if prs > 0.01 {
            painter.rect_filled(rect, r, Color32::from_black_alpha((38.0 * prs) as u8));
        }
        if focus_shown(&resp) {
            painter.rect_stroke(
                rect.expand(1.5),
                radius + 1.5,
                egui::Stroke::new(
                    2.0_f32,
                    token_color(design_palette().focus_ring).gamma_multiply(0.85),
                ),
                egui::StrokeKind::Outside,
            );
        }
        let fg = look.fg.lerp_to_gamma(look.fg_active, act);
        // pop: crisp critically-damped Apple tactile settle
        let now = ctx.input(|i| i.time);
        let pop_key = id.with("pop_t");
        if resp.clicked() {
            ctx.data_mut(|d| d.insert_temp(pop_key, now));
        }
        let pop = match ctx.data(|d| d.get_temp::<f64>(pop_key)) {
            Some(t0) if !motion::reduced(&ctx) && (now - t0) < 0.30 => {
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                0.93 + 0.07 * super::widgets::spring_curve((now - t0) as f32, 0.24, 0.88)
            }
            _ => 1.0,
        };
        let prs_scale = motion::press_scale(&ctx, id, pressed, hovered);
        let scale = prs_scale * pop;
        let icon_rect =
            Rect::from_center_size(rect.center(), (rect.shrink(size * 0.22)).size() * scale);
        // The selected tool's glyph is drawn heavier, as GoodNotes does.
        let weight = if act > 0.5 {
            super::svg_icons::ACTIVE_WEIGHT
        } else {
            100
        };
        if resp.clicked() {
            super::live_icons::tap(&ctx, id, icon.slug());
        }
        super::live_icons::paint_weighted(ui, id, icon_rect, icon.slug(), fg, weight);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    crate::demo::target(tooltip, resp.rect);
    resp
}

/// Interactive square toolbar button with crisp vector icon rendering.
pub fn toolbar_icon_button(
    ui: &mut Ui,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
) -> Response {
    toolbar_icon(ui, icon, active, tooltip, size, false).on_hover_text(tooltip)
}

pub fn dock_icon_button(
    ui: &mut Ui,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
) -> Response {
    toolbar_icon(ui, icon, active, tooltip, size, true)
}

fn toolbar_icon(
    ui: &mut Ui,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
    dock: bool,
) -> Response {
    let light = toolbar_is_light();
    // On glass every tool looks the same, whichever bar it is in.
    let dock = dock && !super::floating::on();
    icon_button(
        ui,
        icon,
        active,
        tooltip,
        size,
        ButtonLook {
            radius: super::theme::control_radius(12),
            active_fill: if dock && !light {
                Color32::from_gray(49)
            } else {
                toolbar_active_pill()
            },
            hover_fill: if dock {
                Color32::TRANSPARENT
            } else if light {
                Color32::from_black_alpha(14)
            } else {
                Color32::from_white_alpha(26)
            },
            fg: if dock && !light {
                Color32::from_gray(195)
            } else {
                toolbar_icon_fg()
            },
            fg_active: if dock && !light {
                Color32::WHITE
            } else {
                toolbar_active_fg()
            },
        },
    )
}

/// Interactive icon button tailored to the document tab bar foreground contrast.
pub fn tab_bar_icon_button(
    ui: &mut Ui,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
) -> Response {
    let light = tab_bar_is_light();
    let fg = tab_bar_icon_fg();
    icon_button(
        ui,
        icon,
        active,
        tooltip,
        size,
        ButtonLook {
            radius: super::theme::control_radius(8),
            active_fill: if light {
                accent_color().gamma_multiply(0.14)
            } else {
                toolbar_active_pill()
            },
            hover_fill: if light {
                Color32::from_black_alpha(12)
            } else {
                Color32::from_white_alpha(26)
            },
            fg,
            fg_active: if light {
                accent_color()
            } else {
                toolbar_active_fg()
            },
        },
    )
    .on_hover_text(tooltip)
}

/// A toolbar icon button whose glyph keeps one colour (for destructive actions).
pub fn icon_button_tinted(
    ui: &mut Ui,
    icon: IconKind,
    tooltip: &str,
    size: f32,
    color: Color32,
) -> Response {
    icon_button(
        ui,
        icon,
        false,
        tooltip,
        size,
        ButtonLook {
            radius: 8,
            active_fill: color.gamma_multiply(0.15),
            hover_fill: color.gamma_multiply(0.12),
            fg: color,
            fg_active: color,
        },
    )
    .on_hover_text(tooltip)
}

/// Adaptive surface icon button (used inside floating pills, light/dark panels, and library header).
pub fn dark_icon_button(
    ui: &mut Ui,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
) -> Response {
    icon_button(
        ui,
        icon,
        active,
        tooltip,
        size,
        ButtonLook {
            radius: super::theme::control_radius(12),
            // GPUI: the selected tool is a pale blue tile with a blue glyph.
            active_fill: if super::floating::on() {
                super::theme::selected_on_glass()
            } else if super::theme::is_dark() {
                accent_color().gamma_multiply(0.35)
            } else {
                Color32::from_rgb(0xE6, 0xEE, 0xFB)
            },
            hover_fill: toolbar_hover(),
            fg: icon_fg(),
            fg_active: super::theme::accent_on_glass(),
        },
    )
    .on_hover_text(tooltip)
}

/// Capsule button: leading icon, label and an optional trailing icon (for example a chevron).
/// 32 px high, 12 px side padding, 8 px gap: all on the grid. Returns the click response.
pub fn pill_button(
    ui: &mut Ui,
    leading: Option<IconKind>,
    label: &str,
    trailing: Option<IconKind>,
    fill: Color32,
    fg: Color32,
) -> Response {
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let flat = fill.a() == 0;
    let icon = 14.0_f32;
    let pad = if flat { 8.0 } else { 10.0 };
    let gap = 6.0;
    let mut w = pad * 2.0 + galley.size().x;
    if leading.is_some() {
        w += icon + gap;
    }
    if trailing.is_some() {
        w += icon + gap;
    }
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx().clone();
        let hov = motion::tween(
            &ctx,
            resp.id.with("hov"),
            (resp.hovered() && !motion::touch(&ctx)) as u8 as f32,
            0.12,
            motion::EASE,
        );
        let prs = motion::tween_move(
            &ctx,
            resp.id.with("prs"),
            resp.is_pointer_button_down_on() as u8 as f32,
            0.1,
            motion::EASE_OUT,
        );
        let body = rect.scale_from_center(1.0 - 0.03 * prs);
        let p = ui.painter();
        let radius = super::theme::control_radius(8);
        p.rect_filled(body, radius, fill);
        if hov > 0.01 {
            p.rect_filled(
                body,
                radius,
                if flat {
                    toolbar_hover().gamma_multiply(hov)
                } else {
                    Color32::from_white_alpha((28.0 * hov) as u8)
                },
            );
        }
        let mut x = body.left() + pad;
        if let Some(i) = leading {
            paint_icon(
                p,
                Rect::from_center_size(
                    Pos2::new(x + icon * 0.5, body.center().y),
                    Vec2::splat(icon),
                ),
                i,
                fg,
            );
            x += icon + gap;
        }
        p.galley(
            Pos2::new(x, body.center().y - galley.size().y * 0.5),
            galley.clone(),
            fg,
        );
        x += galley.size().x + gap;
        if let Some(i) = trailing {
            paint_icon(
                p,
                Rect::from_center_size(
                    Pos2::new(x + icon * 0.5, body.center().y),
                    Vec2::splat(icon * 0.7),
                ),
                i,
                fg,
            );
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    resp
}

/// [`menu_row`] with an optional colour for both icon and label (destructive actions).
pub fn menu_row_tinted(
    ui: &mut Ui,
    icon: IconKind,
    label: &str,
    tint: Option<Color32>,
) -> Response {
    let label_w = ui.fonts_mut(|f| {
        f.layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(FONT_ROW),
            Color32::WHITE,
        )
        .size()
        .x
    });
    let min_w = (label_w + 48.0).max(180.0);
    let row_h = (30.0 * surface_density()).clamp(26.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(min_w), row_h),
        Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx().clone();
        let hov = motion::tween(
            &ctx,
            resp.id.with("hov"),
            (resp.hovered() && !motion::touch(&ctx)) as u8 as f32,
            0.10,
            motion::EASE,
        );
        let prs = motion::press_scale(&ctx, resp.id, resp.is_pointer_button_down_on(), false);
        let p = ui.painter();
        if hov > 0.01 {
            p.rect_filled(rect, 8, toolbar_hover().gamma_multiply(hov));
        }
        let fg = tint.unwrap_or_else(text_primary);
        let ic_col = tint.unwrap_or_else(icon_fg);
        paint_icon(
            p,
            Rect::from_center_size(
                Pos2::new(rect.left() + 18.0, rect.center().y),
                Vec2::splat(ICON_SIZE * prs),
            ),
            icon,
            ic_col,
        );
        p.text(
            Pos2::new(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(FONT_ROW),
            fg,
        );
    }
    resp
}

/// The icon for a known command label, so every menu and drawer row carries one.
pub fn icon_for_label(label: &str) -> Option<IconKind> {
    use IconKind::*;
    Some(match label {
        "Insert Image onto Page..." | "Import stationery image\u{2026}" => Image,
        "Import Pages from PDF / .notes..."
        | "Import Pages..."
        | "Insert Page Before"
        | "Insert Page After" => AddPage,
        "+ Page" => Plus,
        "Duplicate Page" => Duplicate,
        "Rotate Page 90\u{b0}" | "Rotate 90 deg" => Rotate,
        "Export .notes Archive (ZIP)" | "Back up library..." => Export,
        "Copy LaTeX" | "Copy MathML" | "Copy Markdown" => Copy,
        "Show the steps" => Check,
        "Recognize Text (OCR)" | "Recognize Page (OCR)" => Sparkles,
        "Cancel OCR" => Stop,
        "Insert as Note Text" | "Insert recognized text as a text box" => TextBox,
        "Recognize handwriting on this device" => Pen,
        "Scan Notebook" => Search,
        "Translate" | "Translate…" => Translate,
        "Dictate" | "Stop Dictation" => Mic,
        "Stamp on Page" => Elements,
        "Group ink for manual labeling" => Lasso,
        "Auto Flashcards" => Flashcards,
        "Build Mind Map" => Shapes,
        "Stop Recording" | "Stop" => Stop,
        "Close" => Close,
        "Move Up" => ChevronUp,
        "Move Down" => ChevronDown,
        "Delete Page" | "Delete Permanently" | "Move to Trash" | "Trash" | "Delete" => Trash,
        "Restore Folder" | "Restore" | "Restore..." => Undo,
        "Open Folder" | "Open" => Folder,
        "Edit Name & Color…" | "Edit Name & Color..." | "Change Cover…" => Palette,
        "Move Folder…" | "Move Folder..." | "Move…" | "Move..." => Folder,
        "Move Out to Parent" => ChevronUp,
        "Export ZIP (.notesysnote)…"
        | "Export ZIP (.notesysnote)..."
        | "Export ZIP (PDF)…"
        | "Export ZIP (PDF)..."
        | "Export…"
        | "Export..." => Export,
        "Duplicate" => Duplicate,
        "Lock" => BookmarkFilled,
        "Unlock" => Bookmark,
        "Rename" => TextBox,
        "Toggle Favorite" | "Favorite" | "Unfavorite" => Star,
        _ => return None,
    })
}

fn is_destructive(label: &str) -> bool {
    label.contains("Delete") || label.contains("Trash")
}

/// A full-width menu or drawer row for `label`, with consistent height and leading icon.
pub fn row_for(ui: &mut Ui, label: &str) -> Response {
    let ic = icon_for_label(label).unwrap_or(IconKind::Page);
    menu_row_tinted(
        ui,
        ic,
        label,
        is_destructive(label).then_some(ACCENT_DANGER),
    )
}

/// A compact (24 px) icon button for tight rows, with the label as its tooltip.
pub fn compact_for(ui: &mut Ui, label: &str) -> Response {
    match icon_for_label(label) {
        Some(icon) if is_destructive(label) => {
            icon_button_tinted(ui, icon, label, super::grid::COMPACT, ACCENT_DANGER)
        }
        Some(icon) => dark_icon_button(ui, icon, false, label, super::grid::COMPACT),
        None => ui.small_button(label),
    }
}

/// A closed folder.
pub fn paint_folder_art(painter: &Painter, rect: Rect, color: [u8; 3]) {
    super::folder_3d_peek::paint_static_folder(painter, rect, color, 0.0);
}

pub fn paint_icon(painter: &Painter, r: Rect, icon: IconKind, color: Color32) {
    super::svg_icons::paint(painter, r, icon.slug(), color);
}

/// Developer gallery of every icon, large and at toolbar size, in both colours.
pub fn show_gallery(ui: &mut egui::Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        for row in IconKind::ALL.chunks(20) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 4.0);
                for icon in row.iter().copied() {
                    ui.vertical(|ui| {
                        ui.set_width(56.0);
                        let (big, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                        ui.painter().rect_filled(big, 8, fill_soft());
                        paint_icon(ui.painter(), big.shrink(6.0), icon, icon_fg());
                        let (small, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), small, icon, accent_color());
                        ui.label(egui::RichText::new(format!("{icon:?}")).size(8.5));
                    });
                }
            });
            ui.add_space(6.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_paints_something_inside_its_box() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(20.0));
        let mut bad = Vec::new();
        for icon in IconKind::ALL.iter().copied() {
            let mut out = ctx.run_pass(Default::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                paint_icon(&painter, rect, icon, Color32::WHITE);
            });
            out.textures_delta.clear();
            let mut bounds = Rect::NOTHING;
            for clipped in &out.shapes {
                bounds = bounds.union(clipped.shape.visual_bounding_rect());
            }
            if !bounds.is_positive() {
                bad.push(format!("{icon:?} drew nothing"));
            } else if !rect.expand(1.0).contains_rect(bounds) {
                // 1 px of overdraw is the half stroke width; more means the glyph is mis-sized.
                bad.push(format!("{icon:?} spills outside its box: {bounds:?}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn icon_list_has_no_duplicates() {
        for (i, a) in IconKind::ALL.iter().enumerate() {
            assert!(!IconKind::ALL[i + 1..].contains(a), "{a:?} listed twice");
        }
    }
}
