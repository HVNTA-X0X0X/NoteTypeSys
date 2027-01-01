//! Shared UI enums, modal descriptors, and lightweight state types.

use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    Library,
    Workspace,
}

/// What the Undo button of a message takes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undo {
    /// The last edit in the open document.
    Edit,
    /// A notebook that went to the Trash.
    Notebook(Uuid),
    /// A folder that went to the Trash.
    Folder(Uuid),
    /// A Knowledge page that went to the Trash.
    Page(Uuid),
    /// A set of cards that was deleted.
    Deck,
    /// A Knowledge database that was deleted.
    Database(Uuid),
    /// The last change to the calendar.
    Event,
    /// Things in Documents that were moved together.
    Items,
    /// The habit that was deleted last.
    Habit,
}

impl Undo {
    /// Names the dust that flew when the thing was removed.
    pub fn key(self) -> egui::Id {
        egui::Id::unique("notesys_undo").with(match self {
            Self::Edit => Uuid::nil(),
            Self::Notebook(id) | Self::Folder(id) | Self::Page(id) | Self::Database(id) => id,
            Self::Deck | Self::Event | Self::Items | Self::Habit => Uuid::max(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    /// Smart filter: imported or annotated PDF documents.
    Pdfs,
    /// Smart filter: starred / favorite notebooks & folders.
    Starred,
}

impl LibraryFilter {
    pub fn label(self) -> &'static str {
        match self {
            LibraryFilter::All => crate::i18n::say("All"),
            LibraryFilter::Documents => crate::i18n::say("Documents"),
            LibraryFilter::Folders => crate::i18n::say("Folders"),
            LibraryFilter::Pdfs => "PDFs",
            LibraryFilter::Starred => crate::i18n::say("Starred"),
        }
    }
}

impl LibrarySort {
    pub fn label(self) -> &'static str {
        match self {
            LibrarySort::Created => crate::i18n::say("Date Created"),
            LibrarySort::Date => crate::i18n::say("Last Modified"),
            LibrarySort::Name => "Name",
            LibrarySort::Type => "Type",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
            title: crate::i18n::say("Untitled Notebook").into(),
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
    pub review: crate::ui::study_view::Review,
    pub show_answer: bool,
    /// How many cards wait, for the badges, and when that was counted.
    pub due: Option<(usize, std::time::Instant)>,
    /// When the cards of the pages are read again after a change.
    pub read_pages_at: Option<std::time::Instant>,
    /// The last answer of the review is to be taken back.
    pub undo_wanted: bool,
    /// The card whose text is open for editing.
    pub editing: Option<Uuid>,
    /// The set that was deleted last, until another one is.
    pub deleted: Option<crate::model::library::FlashcardDeck>,
    pub new_deck_title: String,
    pub new_card_q: String,
    pub new_card_a: String,
    pub quiz_mode: bool,
    pub quiz_questions: Vec<QuizQuestion>,
    pub quiz_idx: usize,
    pub quiz_score: usize,
    pub quiz_selected: Option<usize>,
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
    pub old: zeroize::Zeroizing<String>,
    pub pw: zeroize::Zeroizing<String>,
    pub pw2: zeroize::Zeroizing<String>,
    pub hint: String,
    pub error: String,
}

impl LockPrompt {
    pub fn new(id: Uuid, mode: LockMode) -> Self {
        Self {
            id,
            mode,
            old: Default::default(),
            pw: Default::default(),
            pw2: Default::default(),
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
