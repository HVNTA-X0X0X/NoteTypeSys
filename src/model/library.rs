use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::document::{CoverStyle, DocumentKind, PaperSize, PaperTemplate, PaperTheme};
use super::ink::{Stroke, TextAlign, TextBox, VectorShape};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Any,
    Notebooks,
    Pdfs,
    Texts,
}

/// A folder that fills itself: all documents that fit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SmartFolder {
    pub id: Uuid,
    pub name: String,
    /// Words that all have to be in the name or the text.
    pub words: String,
    /// Tags of which one is enough.
    pub tags: Vec<String>,
    pub sort: Sort,
    /// Changed within so many days; 0 is any time.
    pub days: u32,
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub id: Uuid,
    pub name: String,
    #[serde(default = "default_workspace")]
    pub workspace: String,
    pub parent_id: Option<Uuid>,
    pub color: [u8; 3],
    pub favorite: bool,
    pub trashed: bool,
    pub created_at: DateTime<Utc>,
    pub modified_at: DateTime<Utc>,
    /// Optional FolderPainter-style vector emblem badge slug.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_badge: Option<String>,
    /// Free position on the library canvas (world units); None = auto-placed.
    #[serde(default)]
    pub pos: Option<(f32, f32)>,
}

fn default_workspace() -> String {
    "Personal".into()
}

impl Folder {
    pub fn new(name: impl Into<String>, parent_id: Option<Uuid>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            workspace: default_workspace(),
            parent_id,
            color: [245, 163, 58], // the Goodnotes orange folder
            favorite: false,
            trashed: false,
            created_at: now,
            modified_at: now,
            icon_badge: None,
            pos: None,
        }
    }
}

/// Lightweight summary stored in library_index.json for instant library startup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotebookMeta {
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub kind: DocumentKind,
    #[serde(default = "default_workspace")]
    pub workspace: String,
    pub folder_id: Option<Uuid>,
    pub cover: CoverStyle,
    pub default_size: PaperSize,
    pub default_template: PaperTemplate,
    pub default_theme: PaperTheme,
    pub page_count: usize,
    pub bookmarked_pages: Vec<usize>,
    pub favorite: bool,
    pub trashed: bool,
    pub is_pdf_document: bool,
    pub created_at: DateTime<Utc>,
    pub modified_at: DateTime<Utc>,
    pub file_size_bytes: u64,
    pub tags: Vec<String>,
    /// Cached searchable text snippet for instant global search.
    #[serde(default)]
    pub search_corpus: String,
    /// Free position on the library canvas (world units); None = auto-placed.
    #[serde(default)]
    pub pos: Option<(f32, f32)>,
    /// Protected by a password. A locked notebook's thumbnail and searchable text are never
    /// stored in the (plaintext) library index.
    #[serde(default)]
    pub locked: bool,
    /// The file below `notebooks`, with `/` between folders. None: it still has the id as its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// Reusable Element (sticker/stamp) saved from lassoed strokes, shapes, or text.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ElementItem {
    #[serde(default)]
    pub tape: Vec<crate::model::ink::TapeStrip>,
    #[serde(default)]
    pub images: Vec<crate::model::ink::PageImage>,
    #[serde(default)]
    pub image_assets: std::collections::HashMap<String, Vec<u8>>,
    #[serde(default)]
    pub sticky_notes: Vec<crate::model::ink::StickyNote>,
    pub id: Uuid,
    pub name: String,
    pub collection: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_stamp: bool,
    pub strokes: Vec<Stroke>,
    pub shapes: Vec<VectorShape>,
    pub text_boxes: Vec<TextBox>,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// Spaced-Repetition Flashcard (backward-compatible SM-2 + FSRS v4 scheduling and source anchors).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Flashcard {
    pub id: Uuid,
    pub question_text: String,
    pub answer_text: String,
    pub question_strokes: Vec<Stroke>,
    pub answer_strokes: Vec<Stroke>,
    pub ease_factor: f32,
    pub interval_days: f32,
    pub repetitions: u32,
    pub next_review: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_notebook_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_page: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_block_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_excerpt_hash: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrong_options: Vec<String>,
    /// FSRS memory stability in days (0.0 for new cards).
    #[serde(default)]
    pub stability: f32,
    /// FSRS item difficulty in 1.0..=10.0 (0.0 for uninitialized cards).
    #[serde(default)]
    pub difficulty: f32,
    #[serde(default)]
    pub lapses: u32,
    #[serde(default)]
    pub suspended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reviewed_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub occlusion_masks: Vec<OcclusionMask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloze_index: Option<u8>,
    /// A stored picture (see `engine::knowledge_blocks`), covered by `occlusion_masks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// The picture belongs to the answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub image_after: bool,
    /// Which of the cards of a line in a page this is (see `engine::page_cards`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub source_slot: u8,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde asks for a reference"
)]
fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// Normalized rectangle hiding part of a diagram/image on a flashcard (RemNote Image Occlusion).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcclusionMask {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub label: String,
}

impl Flashcard {
    pub fn new(question_text: impl Into<String>, answer_text: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            question_text: question_text.into(),
            answer_text: answer_text.into(),
            question_strokes: Vec::new(),
            answer_strokes: Vec::new(),
            ease_factor: 2.5,
            interval_days: 0.0,
            repetitions: 0,
            next_review: Utc::now(),
            source_notebook_id: None,
            source_page: None,
            source_block_id: None,
            source_excerpt_hash: None,
            wrong_options: Vec::new(),
            stability: 0.0,
            difficulty: 0.0,
            lapses: 0,
            suspended: false,
            last_reviewed_at: None,
            occlusion_masks: Vec::new(),
            cloze_index: None,
            image: None,
            image_after: false,
            source_slot: 0,
        }
    }

    /// Create a bidirectional card pair (Forward Q→A and Reverse A→Q) with independent FSRS schedules (C012/F271).
    pub fn bidirectional_pair(
        front: impl Into<String>,
        back: impl Into<String>,
        source_notebook_id: Option<Uuid>,
        source_page: Option<usize>,
    ) -> [Self; 2] {
        let f = front.into();
        let b = back.into();
        let hash = Some(crate::engine::provenance::content_hash64(&format!(
            "{f}
{b}"
        )));
        let mut forward = Self::new(f.clone(), b.clone());
        forward.source_notebook_id = source_notebook_id;
        forward.source_page = source_page;
        forward.source_excerpt_hash = hash;
        let mut reverse = Self::new(b, f);
        reverse.source_notebook_id = source_notebook_id;
        reverse.source_page = source_page;
        reverse.source_excerpt_hash = hash;
        [forward, reverse]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashcardDeck {
    pub id: Uuid,
    pub title: String,
    pub cards: Vec<Flashcard>,
    pub created_at: DateTime<Utc>,
    /// The Knowledge page these cards are written in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_note_id: Option<Uuid>,
    /// Cards whose line is gone from the page, in case it comes back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired: Vec<Flashcard>,
}

impl FlashcardDeck {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            cards: Vec::new(),
            created_at: Utc::now(),
            source_note_id: None,
            retired: Vec::new(),
        }
    }
}

/// Exam preparation & active-recall statistics.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExamStats {
    pub total_reviewed: u64,
    pub total_correct: u64,
    pub streak_days: u32,
    /// The last day on which a card was reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_day: Option<chrono::NaiveDate>,
}

impl ExamStats {
    pub fn answered(&mut self, right: bool, today: chrono::NaiveDate) {
        self.total_reviewed += 1;
        self.total_correct += u64::from(right);
        if self.last_day != Some(today) {
            self.streak_days = self.streak(today) + 1;
            self.last_day = Some(today);
        }
    }

    /// Days in a row with a review, up to today or yesterday.
    pub fn streak(&self, today: chrono::NaiveDate) -> u32 {
        match self.last_day {
            Some(d) if (today - d).num_days() <= 1 => self.streak_days,
            _ => 0,
        }
    }
}

/// Top-level persisted library catalog.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryIndex {
    #[serde(default)]
    pub shared_copies: Vec<Uuid>,
    #[serde(default = "default_workspaces")]
    pub workspaces: Vec<String>,
    #[serde(default = "default_workspace")]
    pub active_workspace: String,
    pub folders: Vec<Folder>,
    pub notebooks: Vec<NotebookMeta>,
    #[serde(default)]
    pub elements: Vec<ElementItem>,
    #[serde(default)]
    pub flashcard_decks: Vec<FlashcardDeck>,
    #[serde(default)]
    pub exam_stats: ExamStats,
    /// When each notebook / folder in the Recycling Bin was put there (they are deleted for good
    /// 30 days later). Kept here, not on the items, so older libraries and the file format are untouched.
    #[serde(default)]
    pub trashed_at: std::collections::HashMap<Uuid, DateTime<Utc>>,
    /// Tabs that stay on the left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_tabs: Vec<Uuid>,
    /// Folders that fill themselves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub smart_folders: Vec<SmartFolder>,
    /// Saved Subject Study Workspaces (C024/F330): remember notebooks, split reference pane, and study deck per subject.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subject_workspaces: Vec<SubjectWorkspaceProfile>,
}

/// Persisted subject-oriented study layout referencing existing notebooks and study decks (C024).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubjectWorkspaceProfile {
    pub id: Uuid,
    pub name: String,
    pub notebook_ids: Vec<Uuid>,
    #[serde(default)]
    pub split_view: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_notebook_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study_deck_id: Option<Uuid>,
    pub saved_at: DateTime<Utc>,
}

fn default_workspaces() -> Vec<String> {
    vec!["Personal".into(), "School".into(), "Work".into()]
}

impl LibraryIndex {
    /// The sets that are not made from a page.
    pub fn own_sets(&self) -> impl Iterator<Item = &FlashcardDeck> {
        let decks = self.flashcard_decks.iter();
        decks.filter(|d| d.source_note_id.is_none())
    }

    /// The set with this name, which is made when there is none.
    pub fn set_named(&mut self, title: &str) -> &mut FlashcardDeck {
        let have = |d: &FlashcardDeck| d.source_note_id.is_none() && d.title == title;
        let i = self
            .flashcard_decks
            .iter()
            .position(have)
            .unwrap_or_else(|| {
                self.flashcard_decks.push(FlashcardDeck::new(title));
                self.flashcard_decks.len() - 1
            });
        &mut self.flashcard_decks[i]
    }

    pub fn seed_defaults() -> Self {
        let mut idx = Self {
            workspaces: default_workspaces(),
            active_workspace: default_workspace(),
            ..Default::default()
        };
        // Default reusable Elements (stickers)
        idx.elements = default_elements();
        idx
    }
}

fn default_elements() -> Vec<ElementItem> {
    use super::ink::{RgbaColor, ShapeKind};
    vec![
        ElementItem {
            id: Uuid::new_v4(),
            name: "Callout Box".into(),
            collection: "Shapes & Callouts".into(),
            tags: vec!["callout".into(), "note".into()],
            shapes: vec![VectorShape::simple(
                ShapeKind::Rectangle,
                vec![(0.0, 0.0), (50.0, 22.0)],
                RgbaColor::rgb(35, 110, 210),
                Some(RgbaColor::new(35, 110, 210, 32)),
                0.7,
            )],
            text_boxes: vec![TextBox {
                id: Uuid::new_v4(),
                x: 3.0,
                y: 4.0,
                width: 44.0,
                height: 14.0,
                text: "Key Note".into(),
                font_size_pt: 12.0,
                color: RgbaColor::rgb(25, 65, 130),
                bold: true,
                ..Default::default()
            }],
            width_mm: 50.0,
            height_mm: 22.0,
            ..Default::default()
        },
        ElementItem {
            id: Uuid::new_v4(),
            name: "Right Arrow".into(),
            collection: "Shapes & Callouts".into(),
            tags: vec!["arrow".into(), "diagram".into()],
            shapes: vec![VectorShape::simple(
                ShapeKind::Arrow,
                vec![(0.0, 6.0), (32.0, 6.0)],
                RgbaColor::rgb(220, 60, 60),
                None,
                0.85,
            )],
            width_mm: 32.0,
            height_mm: 12.0,
            ..Default::default()
        },
        ElementItem {
            id: Uuid::new_v4(),
            name: "Important Badge".into(),
            collection: "Study Stamps".into(),
            tags: vec!["stamp".into(), "review".into()],
            is_stamp: true,
            shapes: vec![VectorShape::simple(
                ShapeKind::Rectangle,
                vec![(0.0, 0.0), (34.0, 12.0)],
                RgbaColor::rgb(215, 75, 45),
                Some(RgbaColor::new(255, 220, 195, 180)),
                0.6,
            )],
            text_boxes: vec![TextBox {
                id: Uuid::new_v4(),
                x: 3.0,
                y: 2.0,
                width: 28.0,
                height: 8.0,
                text: "IMPORTANT".into(),
                font_size_pt: 10.0,
                color: RgbaColor::rgb(185, 40, 25),
                bold: true,
                align: TextAlign::Center,
                ..Default::default()
            }],
            width_mm: 34.0,
            height_mm: 12.0,
            ..Default::default()
        },
        ElementItem {
            id: Uuid::new_v4(),
            name: "Equation Frame".into(),
            collection: "Equations & Math".into(),
            tags: vec!["math".into(), "frame".into()],
            shapes: vec![VectorShape::simple(
                ShapeKind::Rectangle,
                vec![(0.0, 0.0), (54.0, 18.0)],
                RgbaColor::rgb(70, 140, 90),
                Some(RgbaColor::new(225, 248, 232, 160)),
                0.65,
            )],
            text_boxes: vec![TextBox {
                id: Uuid::new_v4(),
                x: 4.0,
                y: 3.0,
                width: 46.0,
                height: 12.0,
                text: "E = mc^2".into(),
                font_size_pt: 13.0,
                color: RgbaColor::rgb(20, 80, 40),
                bold: true,
                italic: true,
                align: TextAlign::Center,
                ..Default::default()
            }],
            width_mm: 54.0,
            height_mm: 18.0,
            ..Default::default()
        },
    ]
}
