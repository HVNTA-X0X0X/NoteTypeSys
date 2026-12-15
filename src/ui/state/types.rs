//! Shared UI enums, modal descriptors, and lightweight state types.

use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};
use std::path::PathBuf;
use std::time::Instant;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    Library,
    Workspace,
}

/// Mutually exclusive top-level centered modal/overlay currently presented above the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveOverlay {
    LockPrompt,
    Settings,
    NewNotebook,
    NewFolder,
    Rename,
    Move,
    Import,
    Export,
    AddPage,
    PageSetup,
    ToolbarCustomize,
    GotoPage,
    DictLookup,
    Signatures,
    Latex,
    Webcam,
    Calibration,
    DocBuilder,
    PdfOps,
    CustomTemplate,
}

/// Action dispatched by a Sileo toast button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastAction {
    Undo,
    Retry,
}

/// Semantic severity/celebration category for stacked Sileo/Sonner-style toasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
    Milestone,
}

/// One toast entry inside the interactive bottom-right Sonner toast stack.
#[derive(Debug, Clone)]
pub struct ToastEntry {
    pub id: u64,
    pub message: String,
    pub kind: ToastKind,
    pub created: Instant,
    pub duration_s: f32,
    pub undo_available: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySection {
    Shared,
    Marketplace,
    Documents,
    Knowledge,
    Favorites,
    StudyDecks,
    Trash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySort {
    Created,
    Date,
    Name,
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryFilter {
    #[default]
    All,
    Documents,
    Folders,
}

impl LibraryFilter {
    pub fn label(self) -> &'static str {
        match self {
            LibraryFilter::All => "All",
            LibraryFilter::Documents => "Documents",
            LibraryFilter::Folders => "Folders",
        }
    }
}

impl LibrarySort {
    pub fn label(self) -> &'static str {
        match self {
            LibrarySort::Created => "Date Created",
            LibrarySort::Date => "Last Modified",
            LibrarySort::Name => "Name",
            LibrarySort::Type => "Type",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTool {
    Pen,
    Eraser,
    Highlighter,
    Shapes,
    Lasso,
    Elements,
    Image,
    TextBox,
    StickyNote,
    Tape,
    LaserPointer,
    PanHand,
    TextSelect,
    Eyedropper,
    FormatPainter,
    Snapshot,
    Hyperlink,
    Measure,
    Redact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaserMode {
    Dot,
    Ribbon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Audio,
    Thumbnails,
    Bookmarks,
    Outline,
    Markups,
    Layers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightDrawer {
    None,
    AddPage,
    PageOptions,
    ShareExport,
    SmartTools,
    ElementsLibrary,
    Settings,
    Audio,
    Knowledge,
}

/// Editor toolbar items, in default order. Prefs store indices into this list.
pub const TOOLBAR_ITEMS: [&str; 12] = [
    "Pen",
    "Eraser",
    "Highlighter",
    "Shapes",
    "Lasso",
    "Elements",
    "Image",
    "Text",
    "Sticky Note",
    "Tape",
    "Laser Pointer",
    "Accessories",
];

/// Keep valid, unique indices in the given order and append any that are missing.
/// Default tool order, as in the GPUI build: lasso, pen, highlighter, eraser, text, elements,
/// image, shapes, sticky note, laser, tape, accessories.
pub const DEFAULT_TOOLBAR_ORDER: [u8; 12] = [4, 0, 2, 1, 7, 5, 6, 3, 8, 10, 9, 11];

pub fn normalize_toolbar_order(order: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for &i in order {
        if (i as usize) < TOOLBAR_ITEMS.len() && !out.contains(&i) {
            out.push(i);
        }
    }
    for i in 0..TOOLBAR_ITEMS.len() as u8 {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct ImportSheet {
    pub path: Option<PathBuf>,
    pub into_current: bool,
    pub position: u8,
}

/// Export sheet: 0 PDF, 1 SVG, 2 .notes archive; range 0 all, 1 current page, 2 custom.
#[derive(Debug, Clone, Default)]
pub struct ExportSheet {
    pub layers: crate::engine::pdf_io::ExportLayers,
    pub format: u8,
    pub range: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertPosition {
    Before,
    After,
    LastPage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PenCursorStyle {
    #[default]
    Circle,
    Dot,
    Crosshair,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportRangeMode {
    AllPages,
    CurrentPage,
    CustomRange,
}

/// One open document tab in the Workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SaveStatus {
    #[default]
    Idle,
    Saving {
        rev: u64,
    },
    Saved {
        rev: u64,
    },
    Failed {
        rev: u64,
        error: String,
    },
}

/// Modal state for creating a customized Notebook.
#[derive(Debug, Clone)]
pub struct NewNotebookModal {
    pub open: bool,
    pub title: String,
    pub cover: CoverStyle,
    pub include_cover: bool,
    pub size: PaperSize,
    pub custom_width_mm: f32,
    pub custom_height_mm: f32,
    pub template: PaperTemplate,
    pub theme: PaperTheme,
    pub landscape: bool,
}

impl Default for NewNotebookModal {
    fn default() -> Self {
        Self {
            open: false,
            title: "Untitled Notebook".into(),
            cover: CoverStyle::Bright,
            include_cover: true,
            size: PaperSize::GoodNotesStandard,
            custom_width_mm: 210.0,
            custom_height_mm: 297.0,
            template: PaperTemplate::RuledNarrow,
            theme: PaperTheme::White,
            landscape: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuizQuestion {
    pub card_id: Uuid,
    pub question: String,
    pub answer: String,
    pub options: Vec<String>,
    pub correct_idx: usize,
    pub source_notebook_id: Option<Uuid>,
    pub source_page: Option<usize>,
}

/// Study / Flashcard review runtime state.
#[derive(Debug, Clone, Default)]
pub struct StudySessionState {
    pub flight: crate::ui::flight::Flight,
    pub selected_deck_id: Option<Uuid>,
    pub reviewing: bool,
    pub current_card_idx: usize,
    pub show_answer: bool,
    pub new_deck_title: String,
    pub new_card_q: String,
    pub new_card_a: String,
    pub quiz_mode: bool,
    pub quiz_questions: Vec<QuizQuestion>,
    pub quiz_idx: usize,
    pub quiz_score: usize,
    pub quiz_selected: Option<usize>,
    /// When false (default), review sessions use FSRS v4 scheduling; when true, classic SM-2.
    pub use_sm2: bool,
    /// Session-only Exam Mode (C012/F321): conceals answer layers and tape strips without mutating document content.
    pub exam_mode: bool,
}

pub fn parse_page_range(spec: &str, total: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(s), Ok(e)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                let lo = s.min(e).max(1);
                let hi = s.max(e).min(total);
                for n in lo..=hi {
                    out.push(n - 1);
                }
            }
        } else if let Ok(n) = p.parse::<usize>()
            && n >= 1
            && n <= total
        {
            out.push(n - 1);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What the password sheet is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum LockMode {
    /// Open a locked notebook; optionally jump to a page afterwards.
    Unlock { jump: Option<usize> },
    /// Put a password on an unlocked notebook.
    Set,
    /// Take the password off (needs the current one).
    Remove,
    /// Replace the password (needs the current one).
    Change,
}

#[derive(Debug, Clone)]
pub struct LockPrompt {
    pub id: Uuid,
    pub mode: LockMode,
    pub old: String,
    pub pw: String,
    pub pw2: String,
    pub hint: String,
    pub error: String,
}

impl LockPrompt {
    pub fn new(id: Uuid, mode: LockMode) -> Self {
        Self {
            id,
            mode,
            old: String::new(),
            pw: String::new(),
            pw2: String::new(),
            hint: String::new(),
            error: String::new(),
        }
    }
}

/// The brush behind the Pencil tool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BrushChoice {
    Builtin(crate::engine::graphite::PencilGrade),
}

impl Default for BrushChoice {
    fn default() -> Self {
        BrushChoice::Builtin(crate::engine::graphite::PencilGrade::Hb)
    }
}
