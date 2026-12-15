//! Standalone NoteTypeSys Knowledge Engine — completely independent from NoteTypeSys notebooks/PDFs.
//!
//! Combines local-first pure-Rust workflows:
//! - **Woday (`woday.app`):** Weekly Grid / Columns / List calendar with category filter pills,
//!   all-day bands, overlap lane layout, Quick Add natural-language parsing (`#tag !high @today`),
//!   and daily Habits with streak tracking.
//! - **Cragnotes (`cragnotes.app`) + Inkwell:** Standalone Markdown notes with covers, icons,
//!   `[[wikilinks]]`, backlinks, per-note version history snapshots, and live inline calculating
//!   Sheets (`=SUM`, `=AVG`, `=MIN`, `=MAX`, `=COUNT`) that feed live charts.
//! - **AppFlowy + Thought Desk + Anytype:** Relational Bases (`Table | Board | Gallery | List`)
//!   and an infinite Spatial Canvas board with connecting edges, persisted strictly in
//!   `app_data_dir()/knowledge_space.json` with zero references to NoteTypeSys Documents.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum KnowledgeSection {
    #[default]
    Today,
    Calendar,
    Journal,
    Tiles,
    Notes,
    Tasks,
    Bases,
    Canvas,
    Graph,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WodayCalendarMode {
    List,
    Columns,
    #[default]
    Grid,
    Month,
}

/// Curated editorial paper themes inspired by Luff Notes (`luffnotes.com`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotePaperStyle {
    #[default]
    Default,
    Aegean,
    Sakura,
    Handwritten,
    Oleo,
    Miami,
    Onyx,
    Graphite,
    Botanical,
}

impl NotePaperStyle {
    pub const ALL: [Self; 9] = [
        Self::Default,
        Self::Aegean,
        Self::Sakura,
        Self::Handwritten,
        Self::Oleo,
        Self::Miami,
        Self::Onyx,
        Self::Graphite,
        Self::Botanical,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Clean",
            Self::Aegean => "Aegean",
            Self::Sakura => "Sakura",
            Self::Handwritten => "Paper",
            Self::Oleo => "Óleo",
            Self::Miami => "Miami",
            Self::Onyx => "Onyx",
            Self::Graphite => "Graphite",
            Self::Botanical => "Botanical",
        }
    }

    /// `(paper_bg_rgb, accent_rgb, ink_rgb)` adapted for light or dark mode.
    pub const fn palette(self, dark: bool) -> Option<([u8; 3], [u8; 3], [u8; 3])> {
        match (self, dark) {
            (Self::Default, _) => None,
            (Self::Aegean, false) => Some(([238, 246, 253], [32, 114, 198], [18, 46, 78])),
            (Self::Aegean, true) => Some(([18, 32, 48], [88, 172, 246], [218, 236, 252])),
            (Self::Sakura, false) => Some(([253, 243, 247], [208, 82, 132], [86, 30, 54])),
            (Self::Sakura, true) => Some(([46, 26, 36], [240, 128, 174], [252, 224, 236])),
            (Self::Handwritten, false) => Some(([252, 248, 236], [166, 122, 62], [58, 46, 32])),
            (Self::Handwritten, true) => Some(([42, 38, 30], [218, 174, 108], [244, 236, 218])),
            (Self::Oleo, false) => Some(([250, 244, 234], [198, 92, 42], [68, 36, 22])),
            (Self::Oleo, true) => Some(([48, 32, 24], [238, 134, 82], [250, 232, 218])),
            (Self::Miami, false) => Some(([238, 251, 250], [18, 168, 162], [18, 66, 68])),
            (Self::Miami, true) => Some(([20, 44, 46], [64, 214, 206], [214, 248, 246])),
            (Self::Onyx, _) => Some(([22, 23, 27], [138, 152, 244], [234, 236, 242])),
            (Self::Graphite, false) => Some(([242, 243, 246], [88, 96, 110], [34, 38, 46])),
            (Self::Graphite, true) => Some(([34, 36, 40], [156, 166, 182], [228, 230, 236])),
            (Self::Botanical, false) => Some(([240, 248, 241], [48, 142, 82], [24, 62, 38])),
            (Self::Botanical, true) => Some(([22, 40, 28], [92, 198, 126], [218, 244, 226])),
        }
    }
}

/// Research citation source attached to a standalone note (Luff Notes Research workflow).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteSource {
    pub id: Uuid,
    pub author: String,
    pub title: String,
    pub year: String,
    pub url: String,
}

impl NoteSource {
    pub fn format_reference(&self) -> String {
        let mut parts = Vec::new();
        if !self.author.trim().is_empty() {
            parts.push(self.author.trim().to_owned());
        }
        if !self.year.trim().is_empty() {
            parts.push(format!("({})", self.year.trim()));
        }
        if !self.title.trim().is_empty() {
            parts.push(format!("\"{}\"", self.title.trim()));
        }
        if !self.url.trim().is_empty() {
            parts.push(self.url.trim().to_owned());
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CategoryTint {
    #[default]
    Sky,
    Rose,
    Mint,
    Amber,
    Lavender,
}

impl CategoryTint {
    pub const ALL: [Self; 5] = [
        Self::Sky,
        Self::Rose,
        Self::Mint,
        Self::Amber,
        Self::Lavender,
    ];

    pub const fn light_palette(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            Self::Sky => ([214, 240, 255], [38, 152, 224], [14, 72, 114]),
            Self::Rose => ([255, 222, 234], [226, 78, 134], [122, 24, 62]),
            Self::Mint => ([218, 245, 224], [52, 174, 92], [20, 88, 44]),
            Self::Amber => ([255, 238, 208], [230, 146, 28], [116, 68, 10]),
            Self::Lavender => ([232, 226, 255], [134, 104, 224], [64, 42, 128]),
        }
    }

    pub const fn dark_palette(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            Self::Sky => ([24, 52, 74], [72, 184, 248], [202, 234, 255]),
            Self::Rose => ([70, 28, 46], [244, 112, 162], [255, 212, 228]),
            Self::Mint => ([24, 58, 36], [76, 206, 120], [204, 246, 218]),
            Self::Amber => ([70, 50, 18], [248, 174, 58], [255, 234, 194]),
            Self::Lavender => ([46, 36, 76], [166, 140, 248], [228, 220, 255]),
        }
    }

    #[allow(dead_code)]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sky => "Sky",
            Self::Rose => "Rose",
            Self::Mint => "Mint",
            Self::Amber => "Amber",
            Self::Lavender => "Lavender",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarCategory {
    pub id: Uuid,
    pub name: String,
    pub tint: CategoryTint,
    pub visible: bool,
}

impl Default for CalendarCategory {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: "Personal".to_owned(),
            tint: CategoryTint::Sky,
            visible: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeEvent {
    pub id: Uuid,
    pub title: String,
    pub date: String,
    pub all_day: bool,
    pub start_min: u16,
    pub end_min: u16,
    pub category_id: Uuid,
    pub notes: String,
    pub linked_note_id: Option<Uuid>,
}

impl Default for KnowledgeEvent {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: String::new(),
            date: Local::now().date_naive().format("%Y-%m-%d").to_string(),
            all_day: false,
            start_min: 9 * 60,
            end_min: 10 * 60,
            category_id: Uuid::nil(),
            notes: String::new(),
            linked_note_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TaskPriority {
    Low,
    #[default]
    Normal,
    High,
}

impl TaskPriority {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::High => "High",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeTask {
    pub id: Uuid,
    pub title: String,
    pub done: bool,
    pub due_date: Option<String>,
    pub priority: TaskPriority,
    pub tags: Vec<String>,
    pub linked_note_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

impl Default for KnowledgeTask {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: String::new(),
            done: false,
            due_date: None,
            priority: TaskPriority::Normal,
            tags: Vec::new(),
            linked_note_id: None,
            created_at: Utc::now(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeHabit {
    pub id: Uuid,
    pub name: String,
    pub tint: CategoryTint,
    pub completed_dates: BTreeSet<String>,
}

impl Default for KnowledgeHabit {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: "Daily Review".to_owned(),
            tint: CategoryTint::Mint,
            completed_dates: BTreeSet::new(),
        }
    }
}

impl KnowledgeHabit {
    pub fn streak_on(&self, today: NaiveDate) -> usize {
        let mut streak = 0usize;
        let mut cursor = today;
        if !self
            .completed_dates
            .contains(&cursor.format("%Y-%m-%d").to_string())
        {
            cursor -= Duration::days(1);
        }
        while self
            .completed_dates
            .contains(&cursor.format("%Y-%m-%d").to_string())
        {
            streak += 1;
            cursor -= Duration::days(1);
        }
        streak
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct InlineSheet {
    pub id: Uuid,
    pub title: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub show_chart: bool,
}

impl Default for InlineSheet {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: "Sheet".to_owned(),
            headers: vec!["Item".into(), "Value".into(), "Target".into()],
            rows: vec![
                vec!["Study hours".into(), "14".into(), "18".into()],
                vec!["Exercises".into(), "22".into(), "20".into()],
                vec!["Total".into(), "=SUM(B1:B2)".into(), "=SUM(C1:C2)".into()],
            ],
            show_chart: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NoteSnapshot {
    pub saved_at: DateTime<Utc>,
    pub title: String,
    pub body: String,
}

/// Curated Notion page cover banners (top RGB, bottom RGB) for light/dark themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotionCover {
    #[default]
    None,
    Sunset,
    Ocean,
    Forest,
    Lavender,
    Rose,
    Amber,
    Slate,
    Midnight,
}

impl NotionCover {
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Sunset,
        Self::Ocean,
        Self::Forest,
        Self::Lavender,
        Self::Rose,
        Self::Amber,
        Self::Slate,
        Self::Midnight,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "No Cover",
            Self::Sunset => "Sunset",
            Self::Ocean => "Ocean",
            Self::Forest => "Forest",
            Self::Lavender => "Lavender",
            Self::Rose => "Rose",
            Self::Amber => "Amber",
            Self::Slate => "Slate",
            Self::Midnight => "Midnight",
        }
    }

    pub const fn gradient(self) -> Option<([u8; 3], [u8; 3])> {
        match self {
            Self::None => None,
            Self::Sunset => Some(([234, 88, 62], [178, 52, 92])),
            Self::Ocean => Some(([34, 118, 212], [22, 68, 134])),
            Self::Forest => Some(([34, 138, 92], [20, 74, 58])),
            Self::Lavender => Some(([122, 86, 214], [74, 52, 146])),
            Self::Rose => Some(([204, 72, 126], [134, 42, 84])),
            Self::Amber => Some(([212, 134, 34], [146, 76, 22])),
            Self::Slate => Some(([72, 84, 102], [38, 46, 58])),
            Self::Midnight => Some(([28, 34, 54], [14, 16, 24])),
        }
    }
}

/// Notion page typography choices (`Default` Sans, `Serif`, `Mono`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotionPageFont {
    #[default]
    Sans,
    Serif,
    Mono,
}

impl NotionPageFont {
    pub const ALL: [Self; 3] = [Self::Sans, Self::Serif, Self::Mono];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sans => "Default",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
        }
    }
}

/// Inline discussion comment attached to a Notion page.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PageComment {
    pub id: Uuid,
    pub author: String,
    pub text: String,
    pub resolved: bool,
    pub created_at: DateTime<Utc>,
}

impl Default for PageComment {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            author: "You".to_owned(),
            text: String::new(),
            resolved: false,
            created_at: Utc::now(),
        }
    }
}

/// Complete 18-type Notion block taxonomy supporting Slash Commands (`/`) & live Markdown conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotionBlockKind {
    #[default]
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    BulletList,
    NumberedList,
    Todo,
    Toggle,
    ToggleHeading,
    Callout,
    Quote,
    Code,
    Divider,
    TableOfContents,
    Equation,
    Bookmark,
    Columns2,
    SyncedBlock,
    Button,
    SimpleTable,
    PageLink,
    InlineDatabase,
}

impl NotionBlockKind {
    pub const SLASH_ITEMS: [Self; 22] = [
        Self::Paragraph,
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::Todo,
        Self::BulletList,
        Self::NumberedList,
        Self::Toggle,
        Self::ToggleHeading,
        Self::Callout,
        Self::Quote,
        Self::Code,
        Self::Divider,
        Self::TableOfContents,
        Self::Equation,
        Self::Bookmark,
        Self::Columns2,
        Self::SyncedBlock,
        Self::Button,
        Self::SimpleTable,
        Self::PageLink,
        Self::InlineDatabase,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Paragraph => "Text",
            Self::Heading1 => "Heading 1",
            Self::Heading2 => "Heading 2",
            Self::Heading3 => "Heading 3",
            Self::BulletList => "Bulleted list",
            Self::NumberedList => "Numbered list",
            Self::Todo => "To-do list",
            Self::Toggle => "Toggle list",
            Self::ToggleHeading => "Toggle heading",
            Self::Callout => "Callout",
            Self::Quote => "Quote",
            Self::Code => "Code / Mermaid",
            Self::Divider => "Divider",
            Self::TableOfContents => "Table of contents",
            Self::Equation => "Block equation",
            Self::Bookmark => "Web bookmark",
            Self::Columns2 => "2 columns",
            Self::SyncedBlock => "Synced block",
            Self::Button => "Action button",
            Self::SimpleTable => "Table",
            Self::PageLink => "Sub-page",
            Self::InlineDatabase => "Linked database",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Paragraph => "Plain body text block",
            Self::Heading1 => "Big section heading",
            Self::Heading2 => "Medium section heading",
            Self::Heading3 => "Small section heading",
            Self::BulletList => "Simple bulleted list item",
            Self::NumberedList => "List with automatic numbering",
            Self::Todo => "Track tasks with a checkbox",
            Self::Toggle => "Collapsible content section",
            Self::ToggleHeading => "Collapsible section heading",
            Self::Callout => "Make key writing stand out",
            Self::Quote => "Capture a quote or excerpt",
            Self::Code => "Code snippet or offline Mermaid chart",
            Self::Divider => "Visually divide blocks",
            Self::TableOfContents => "Auto-outline of page headings",
            Self::Equation => "Display math / TeX formula",
            Self::Bookmark => "Save a clickable link card",
            Self::Columns2 => "Side-by-side 2-column layout",
            Self::SyncedBlock => "Edit once, sync across pages",
            Self::Button => "1-click automation (add row / page / log)",
            Self::SimpleTable => "Editable rows and columns",
            Self::PageLink => "Embed a nested sub-page",
            Self::InlineDatabase => "Embed a live 9-view linked database",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Paragraph => "T",
            Self::Heading1 => "H1",
            Self::Heading2 => "H2",
            Self::Heading3 => "H3",
            Self::BulletList => "•",
            Self::NumberedList => "1.",
            Self::Todo => "☑",
            Self::Toggle => "▸",
            Self::ToggleHeading => "▾H",
            Self::Callout => "◈",
            Self::Quote => "”",
            Self::Code => "</>",
            Self::Divider => "—",
            Self::TableOfContents => "≡",
            Self::Equation => "∑",
            Self::Bookmark => "⌘",
            Self::Columns2 => "◫",
            Self::SyncedBlock => "↻",
            Self::Button => "⚡",
            Self::SimpleTable => "▦",
            Self::PageLink => "↗",
            Self::InlineDatabase => "⊞",
        }
    }

    pub const fn category(self) -> &'static str {
        match self {
            Self::Paragraph | Self::Heading1 | Self::Heading2 | Self::Heading3 => "BASIC BLOCKS",
            Self::Todo
            | Self::BulletList
            | Self::NumberedList
            | Self::Toggle
            | Self::ToggleHeading => "LISTS & TOGGLES",
            Self::Callout | Self::Quote | Self::Code | Self::Divider => "CALLOUT & MEDIA",
            Self::TableOfContents
            | Self::Equation
            | Self::Bookmark
            | Self::Columns2
            | Self::SyncedBlock
            | Self::Button => "ADVANCED BLOCKS",
            Self::SimpleTable | Self::PageLink | Self::InlineDatabase => "DATABASE & PAGES",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NotionBlock {
    pub id: Uuid,
    pub kind: NotionBlockKind,
    pub text: String,
    /// Inner body for `Toggle`, language for `Code`, glyph for `Callout`, URL for `Bookmark`,
    /// or right-column text for `Columns2`.
    pub details: String,
    /// Checked state (`Todo`) or expanded state (`Toggle`).
    pub checked: bool,
    /// Optional tint for `Callout` or highlighted blocks.
    pub tint: Option<CategoryTint>,
    /// Linked page ID (`PageLink`), database ID (`InlineDatabase`), or Synced Block group ID (`SyncedBlock`).
    pub target_id: Option<Uuid>,
    /// Cell rows for `SimpleTable`.
    pub table_rows: Vec<Vec<String>>,
    /// Independent view mode override for Linked `InlineDatabase` blocks.
    #[serde(default)]
    pub view_override: Option<BaseViewMode>,
    /// Independent filter override for Linked `InlineDatabase` blocks.
    #[serde(default)]
    pub filter_override: String,
}

impl Default for NotionBlock {
    fn default() -> Self {
        Self::new(NotionBlockKind::Paragraph, "")
    }
}

impl NotionBlock {
    pub fn new(kind: NotionBlockKind, text: impl Into<String>) -> Self {
        let details = match kind {
            NotionBlockKind::Code => "rust".to_owned(),
            NotionBlockKind::Callout => "✦".to_owned(),
            NotionBlockKind::Bookmark => "https://".to_owned(),
            NotionBlockKind::Columns2 => "Right column notes…".to_owned(),
            NotionBlockKind::Button => "add_row".to_owned(),
            _ => String::new(),
        };
        let tint = if kind == NotionBlockKind::Callout {
            Some(CategoryTint::Sky)
        } else {
            None
        };
        let target_id = if kind == NotionBlockKind::SyncedBlock {
            Some(Uuid::new_v4())
        } else {
            None
        };
        let table_rows = if kind == NotionBlockKind::SimpleTable {
            vec![
                vec!["Topic".into(), "Status".into(), "Notes".into()],
                vec!["Item 1".into(), "In Progress".into(), "".into()],
                vec!["Item 2".into(), "Planned".into(), "".into()],
            ]
        } else {
            Vec::new()
        };
        Self {
            id: Uuid::new_v4(),
            kind,
            text: text.into(),
            details,
            checked: false,
            tint,
            target_id,
            table_rows,
            view_override: None,
            filter_override: String::new(),
        }
    }
}

/// Curated 1-click Notion starter templates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotionTemplate {
    Blank,
    ClassNotes,
    ProjectHub,
    WeeklyAgenda,
    MeetingNotes,
    ReadingList,
}

impl NotionTemplate {
    pub const ALL: [Self; 6] = [
        Self::Blank,
        Self::ClassNotes,
        Self::ProjectHub,
        Self::WeeklyAgenda,
        Self::MeetingNotes,
        Self::ReadingList,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Blank => "Blank Page",
            Self::ClassNotes => "Class & Lecture Notes",
            Self::ProjectHub => "Project Hub",
            Self::WeeklyAgenda => "Weekly Planner",
            Self::MeetingNotes => "Meeting Notes",
            Self::ReadingList => "Reading & Study List",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Blank => "Start fresh with a clean Notion canvas",
            Self::ClassNotes => "TOC, equations, recall toggles, and review checklist",
            Self::ProjectHub => "Callout brief, 2-column goals, milestones table & actions",
            Self::WeeklyAgenda => "Top priorities, daily focus toggles, and reflection",
            Self::MeetingNotes => "Agenda, decisions callout, and assigned follow-ups",
            Self::ReadingList => "Curated sources table with bookmarks and takeaways",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Blank => "◇",
            Self::ClassNotes => "◈",
            Self::ProjectHub => "◆",
            Self::WeeklyAgenda => "◷",
            Self::MeetingNotes => "✎",
            Self::ReadingList => "★",
        }
    }

    pub const fn cover(self) -> NotionCover {
        match self {
            Self::Blank => NotionCover::None,
            Self::ClassNotes => NotionCover::Ocean,
            Self::ProjectHub => NotionCover::Sunset,
            Self::WeeklyAgenda => NotionCover::Forest,
            Self::MeetingNotes => NotionCover::Lavender,
            Self::ReadingList => NotionCover::Amber,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeNote {
    pub id: Uuid,
    pub title: String,
    /// BookStack Book / Docmost Space collection name.
    pub folder: String,
    /// Optional parent note ID for nested BookStack chapters / Trilium / Docmost page trees.
    pub parent_id: Option<Uuid>,
    /// Outline-style document verification timestamp.
    pub verified_at: Option<DateTime<Utc>>,
    pub tint: CategoryTint,
    pub style: NotePaperStyle,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub properties: BTreeMap<String, String>,
    /// Notion page icon glyph.
    pub icon: String,
    /// Notion full-bleed cover gradient.
    pub cover: NotionCover,
    /// Notion page font (`Default`, `Serif`, `Mono`).
    pub font: NotionPageFont,
    /// Notion full-width canvas toggle.
    pub full_width: bool,
    /// Notion small-text density toggle.
    pub small_text: bool,
    /// Notion page lock (read-only) toggle.
    pub locked: bool,
    /// Soft-delete into Notion Trash.
    pub trashed: bool,
    /// Ordered typed Notion blocks.
    pub blocks: Vec<NotionBlock>,
    /// Inline Notion page discussion comments.
    pub comments: Vec<PageComment>,
    pub body: String,
    pub sheets: Vec<InlineSheet>,
    pub sources: Vec<NoteSource>,
    pub history: Vec<NoteSnapshot>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Default for KnowledgeNote {
    fn default() -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            title: "Untitled Note".to_owned(),
            folder: "Inbox".to_owned(),
            parent_id: None,
            verified_at: None,
            tint: CategoryTint::Sky,
            style: NotePaperStyle::Default,
            pinned: false,
            tags: Vec::new(),
            properties: BTreeMap::new(),
            icon: "◇".to_owned(),
            cover: NotionCover::None,
            font: NotionPageFont::Sans,
            full_width: false,
            small_text: false,
            locked: false,
            trashed: false,
            blocks: Vec::new(),
            comments: Vec::new(),
            body: String::new(),
            sheets: Vec::new(),
            sources: Vec::new(),
            history: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

impl KnowledgeNote {
    /// Lazily convert legacy Markdown `body` into structured [`NotionBlock`]s if `blocks` is empty.
    pub fn ensure_blocks(&mut self) {
        if !self.blocks.is_empty() {
            return;
        }
        if self.body.trim().is_empty() {
            self.blocks
                .push(NotionBlock::new(NotionBlockKind::Paragraph, ""));
            return;
        }
        let mut in_code = false;
        let mut code_lang = String::new();
        let mut code_buf = Vec::new();
        for raw in self.body.lines() {
            let t = raw.trim();
            if let Some(rest) = t.strip_prefix("```") {
                if in_code {
                    let mut b = NotionBlock::new(NotionBlockKind::Code, code_buf.join("\n"));
                    if !code_lang.is_empty() {
                        b.details = std::mem::take(&mut code_lang);
                    }
                    self.blocks.push(b);
                    code_buf.clear();
                    in_code = false;
                } else {
                    code_lang = rest.trim().to_owned();
                    in_code = true;
                }
                continue;
            }
            if in_code {
                code_buf.push(raw.to_owned());
                continue;
            }
            if t.is_empty() {
                continue;
            }
            if t == "---" || t == "***" {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Divider, ""));
            } else if let Some(h) = t.strip_prefix("### ") {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Heading3, h.trim()));
            } else if let Some(h) = t.strip_prefix("## ") {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Heading2, h.trim()));
            } else if let Some(h) = t.strip_prefix("# ") {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Heading1, h.trim()));
            } else if let Some(rest) = t
                .strip_prefix("- [x] ")
                .or_else(|| t.strip_prefix("- [X] "))
            {
                let mut b = NotionBlock::new(NotionBlockKind::Todo, rest.trim());
                b.checked = true;
                self.blocks.push(b);
            } else if let Some(rest) = t.strip_prefix("- [ ] ") {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Todo, rest.trim()));
            } else if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::BulletList, rest.trim()));
            } else if let Some(rest) = t.strip_prefix("> ") {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Quote, rest.trim()));
            } else if let Some(eq) = t.strip_prefix("$$").and_then(|s| s.strip_suffix("$$")) {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Equation, eq.trim()));
            } else if t.len() > 3 && t.as_bytes()[0].is_ascii_digit() && t[1..].starts_with(". ") {
                self.blocks.push(NotionBlock::new(
                    NotionBlockKind::NumberedList,
                    t[3..].trim(),
                ));
            } else {
                self.blocks
                    .push(NotionBlock::new(NotionBlockKind::Paragraph, raw));
            }
        }
        if in_code && !code_buf.is_empty() {
            let mut b = NotionBlock::new(NotionBlockKind::Code, code_buf.join("\n"));
            if !code_lang.is_empty() {
                b.details = code_lang;
            }
            self.blocks.push(b);
        }
        if self.blocks.is_empty() {
            self.blocks
                .push(NotionBlock::new(NotionBlockKind::Paragraph, ""));
        }
    }

    /// Synchronize plain Markdown `body` from `blocks` so search, wikilinks, TOC, and `.md` export stay live.
    pub fn sync_body_from_blocks(&mut self) {
        if self.blocks.is_empty() {
            return;
        }
        let mut lines = Vec::with_capacity(self.blocks.len() + 4);
        let mut num_idx = 0usize;
        for b in &self.blocks {
            if b.kind != NotionBlockKind::NumberedList {
                num_idx = 0;
            }
            match b.kind {
                NotionBlockKind::Paragraph => lines.push(b.text.clone()),
                NotionBlockKind::Heading1 => lines.push(format!("# {}", b.text)),
                NotionBlockKind::Heading2 => lines.push(format!("## {}", b.text)),
                NotionBlockKind::Heading3 => lines.push(format!("### {}", b.text)),
                NotionBlockKind::BulletList => lines.push(format!("- {}", b.text)),
                NotionBlockKind::NumberedList => {
                    num_idx += 1;
                    lines.push(format!("{num_idx}. {}", b.text));
                }
                NotionBlockKind::Todo => {
                    let box_s = if b.checked { "x" } else { " " };
                    lines.push(format!("- [{box_s}] {}", b.text));
                }
                NotionBlockKind::Toggle | NotionBlockKind::ToggleHeading => {
                    lines.push(format!("▸ {}", b.text));
                    if !b.details.trim().is_empty() {
                        lines.push(b.details.clone());
                    }
                }
                NotionBlockKind::Button => {
                    lines.push(format!(
                        "[⚡ {}]",
                        if b.text.trim().is_empty() {
                            "Action"
                        } else {
                            b.text.trim()
                        }
                    ));
                }
                NotionBlockKind::Callout => lines.push(format!("> {} {}", b.details, b.text)),
                NotionBlockKind::Quote => lines.push(format!("> {}", b.text)),
                NotionBlockKind::Code => {
                    lines.push(format!("```{}", b.details));
                    lines.push(b.text.clone());
                    lines.push("```".into());
                }
                NotionBlockKind::Divider => lines.push("---".into()),
                NotionBlockKind::TableOfContents => lines.push("[TOC]".into()),
                NotionBlockKind::Equation => lines.push(format!("$${}$$", b.text.trim())),
                NotionBlockKind::Bookmark => {
                    lines.push(format!("[{}]({})", b.text.trim(), b.details.trim()))
                }
                NotionBlockKind::Columns2 => {
                    lines.push(b.text.clone());
                    if !b.details.trim().is_empty() {
                        lines.push(b.details.clone());
                    }
                }
                NotionBlockKind::SyncedBlock => lines.push(b.text.clone()),
                NotionBlockKind::PageLink => {
                    if !b.text.trim().is_empty() {
                        lines.push(format!("[[{}]]", b.text.trim()));
                    }
                }
                NotionBlockKind::InlineDatabase => {
                    if !b.text.trim().is_empty() {
                        lines.push(format!("Database: {}", b.text.trim()));
                    }
                }
                NotionBlockKind::SimpleTable => {
                    for (ri, row) in b.table_rows.iter().enumerate() {
                        lines.push(format!("| {} |", row.join(" | ")));
                        if ri == 0 {
                            let sep: Vec<&str> = row.iter().map(|_| "---").collect();
                            lines.push(format!("| {} |", sep.join(" | ")));
                        }
                    }
                }
            }
        }
        self.body = lines.join("\n");
    }

    /// Build a ready-to-edit page from a curated Notion template.
    pub fn from_notion_template(tpl: NotionTemplate) -> Self {
        let mut n = Self::default();
        n.icon = tpl.icon().to_owned();
        n.cover = tpl.cover();
        n.folder = "Workspace".to_owned();
        match tpl {
            NotionTemplate::Blank => {
                n.title = "Untitled".to_owned();
                n.blocks = vec![NotionBlock::new(NotionBlockKind::Paragraph, "")];
            }
            NotionTemplate::ClassNotes => {
                n.title = "Class Notes".to_owned();
                n.tags = vec!["study".into(), "notes".into()];
                n.properties.insert("Subject".into(), "Physics".into());
                n.properties.insert("Status".into(), "In Progress".into());
                let mut callout = NotionBlock::new(
                    NotionBlockKind::Callout,
                    "Summarize the core principle in one sentence right after class.",
                );
                callout.tint = Some(CategoryTint::Sky);
                let mut tog = NotionBlock::new(NotionBlockKind::Toggle, "Active Recall Question 1");
                tog.details = "Write your answer from memory before expanding.".into();
                n.blocks = vec![
                    NotionBlock::new(NotionBlockKind::TableOfContents, ""),
                    callout,
                    NotionBlock::new(NotionBlockKind::Heading2, "Key Concepts & Equations"),
                    NotionBlock::new(NotionBlockKind::Equation, "E = mc^2   ·   F = ma"),
                    NotionBlock::new(NotionBlockKind::BulletList, "Core definition and units"),
                    NotionBlock::new(NotionBlockKind::Heading2, "Active Recall"),
                    tog,
                    NotionBlock::new(NotionBlockKind::Divider, ""),
                    NotionBlock::new(NotionBlockKind::Heading3, "Review Checklist"),
                    NotionBlock::new(NotionBlockKind::Todo, "Summarize key formulas"),
                    NotionBlock::new(NotionBlockKind::Todo, "Solve 3 practice problems"),
                ];
            }
            NotionTemplate::ProjectHub => {
                n.title = "Project Hub".to_owned();
                n.tags = vec!["project".into()];
                n.properties.insert("Status".into(), "In Progress".into());
                n.properties.insert("Priority".into(), "High".into());
                let mut callout = NotionBlock::new(
                    NotionBlockKind::Callout,
                    "Mission: Define clear scope, milestones, and deliverables.",
                );
                callout.tint = Some(CategoryTint::Amber);
                let mut cols = NotionBlock::new(
                    NotionBlockKind::Columns2,
                    "Goals\n- Ship clean v1\n- Zero regressions",
                );
                cols.details = "Scope\n- Local-first speed\n- Clean Notion ergonomics".into();
                let mut tbl = NotionBlock::new(NotionBlockKind::SimpleTable, "");
                tbl.table_rows = vec![
                    vec!["Milestone".into(), "Status".into(), "Target".into()],
                    vec![
                        "Architecture & Design".into(),
                        "Done".into(),
                        "Week 1".into(),
                    ],
                    vec![
                        "Core Implementation".into(),
                        "In Progress".into(),
                        "Week 2".into(),
                    ],
                    vec!["Polish & Ship".into(), "Planned".into(), "Week 3".into()],
                ];
                n.blocks = vec![
                    callout,
                    cols,
                    NotionBlock::new(NotionBlockKind::Heading2, "Milestones"),
                    tbl,
                    NotionBlock::new(NotionBlockKind::Heading2, "Next Actions"),
                    NotionBlock::new(NotionBlockKind::Todo, "Review open items"),
                    NotionBlock::new(NotionBlockKind::Todo, "Verify edge cases"),
                ];
            }
            NotionTemplate::WeeklyAgenda => {
                n.title = "Weekly Planner".to_owned();
                n.tags = vec!["planning".into()];
                let mut mon = NotionBlock::new(NotionBlockKind::Toggle, "Monday — Focus & Setup");
                mon.checked = true;
                mon.details = "- Top priority block\n- Review deadlines".into();
                let mut wed = NotionBlock::new(NotionBlockKind::Toggle, "Mid-Week Check-in");
                wed.details = "- Clear inbox & adjust schedule".into();
                n.blocks = vec![
                    NotionBlock::new(NotionBlockKind::Heading2, "Top 3 Goals This Week"),
                    NotionBlock::new(NotionBlockKind::Todo, "Finish primary milestone"),
                    NotionBlock::new(NotionBlockKind::Todo, "Stay consistent on daily study"),
                    NotionBlock::new(NotionBlockKind::Todo, "Weekly review on Sunday"),
                    NotionBlock::new(NotionBlockKind::Divider, ""),
                    mon,
                    wed,
                ];
            }
            NotionTemplate::MeetingNotes => {
                n.title = "Meeting Notes".to_owned();
                n.tags = vec!["meeting".into()];
                n.properties.insert(
                    "Date".into(),
                    Local::now().date_naive().format("%Y-%m-%d").to_string(),
                );
                let mut q = NotionBlock::new(
                    NotionBlockKind::Quote,
                    "Key decision: agree on next steps before wrapping up.",
                );
                q.tint = Some(CategoryTint::Lavender);
                n.blocks = vec![
                    NotionBlock::new(NotionBlockKind::Heading2, "Agenda"),
                    NotionBlock::new(NotionBlockKind::NumberedList, "Status updates"),
                    NotionBlock::new(NotionBlockKind::NumberedList, "Open questions"),
                    NotionBlock::new(NotionBlockKind::Heading2, "Decisions"),
                    q,
                    NotionBlock::new(NotionBlockKind::Heading2, "Action Items"),
                    NotionBlock::new(NotionBlockKind::Todo, "Send summary & follow-up"),
                ];
            }
            NotionTemplate::ReadingList => {
                n.title = "Reading & Study List".to_owned();
                n.tags = vec!["reading".into(), "resources".into()];
                let mut bm =
                    NotionBlock::new(NotionBlockKind::Bookmark, "The Rust Performance Book");
                bm.details = "https://nnethercote.github.io/perf-book/".into();
                let mut tbl = NotionBlock::new(NotionBlockKind::SimpleTable, "");
                tbl.table_rows = vec![
                    vec!["Title".into(), "Type".into(), "Status".into()],
                    vec![
                        "Chapter 4 Summary".into(),
                        "Article".into(),
                        "Reading".into(),
                    ],
                    vec!["Reference Handbook".into(), "Book".into(), "Queued".into()],
                ];
                n.blocks = vec![
                    NotionBlock::new(
                        NotionBlockKind::Paragraph,
                        "Collect books, papers, lectures, and key takeaways in one place.",
                    ),
                    bm,
                    tbl,
                    NotionBlock::new(NotionBlockKind::Heading3, "Highlights"),
                    NotionBlock::new(NotionBlockKind::Quote, "Capture memorable insights here."),
                ];
            }
        }
        n.sync_body_from_blocks();
        n
    }

    /// Extract Markdown `# / ## / ###` headings for the Outline / Docmost Table of Contents.
    pub fn headings(&self) -> Vec<(u8, String)> {
        let mut out = Vec::new();
        for line in self.body.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("### ") {
                let t = rest.trim();
                if !t.is_empty() {
                    out.push((3, t.to_owned()));
                }
            } else if let Some(rest) = trimmed.strip_prefix("## ") {
                let t = rest.trim();
                if !t.is_empty() {
                    out.push((2, t.to_owned()));
                }
            } else if let Some(rest) = trimmed.strip_prefix("# ") {
                let t = rest.trim();
                if !t.is_empty() {
                    out.push((1, t.to_owned()));
                }
            }
        }
        out
    }

    #[inline]
    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }

    #[inline]
    pub fn reading_minutes(&self) -> usize {
        (self.word_count().saturating_add(199) / 200).max(1)
    }

    pub fn wikilinks(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = self.body.as_str();
        while let Some(start) = rest.find("[[") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("]]") {
                let raw = after[..end].trim();
                let target = raw.split('|').next().unwrap_or(raw).trim();
                if !target.is_empty() {
                    out.push(target.to_owned());
                }
                rest = &after[end + 2..];
            } else {
                break;
            }
        }
        out
    }

    /// Serialize this standalone note to plain Markdown with YAML frontmatter and Markdown tables
    /// for every inline calculating Sheet (Cragnotes plain-files workflow).
    pub fn to_plain_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(
            "---
",
        );
        out.push_str(&format!(
            "title: {}
",
            self.title
        ));
        out.push_str(&format!(
            "folder: {}
",
            self.folder
        ));
        if !self.tags.is_empty() {
            out.push_str(&format!(
                "tags: [{}]
",
                self.tags.join(", ")
            ));
        }
        for (k, v) in &self.properties {
            out.push_str(&format!(
                "{k}: {v}
"
            ));
        }
        out.push_str(
            "---

",
        );
        out.push_str(&self.body);
        if !self.body.ends_with('\n') {
            out.push('\n');
        }
        for sheet in &self.sheets {
            out.push_str(&format!(
                "
### {}

",
                sheet.title
            ));
            if !sheet.headers.is_empty() {
                out.push_str("| ");
                out.push_str(&sheet.headers.join(" | "));
                out.push_str(
                    " |
| ",
                );
                out.push_str(
                    &sheet
                        .headers
                        .iter()
                        .map(|_| "---")
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
                out.push_str(
                    " |
",
                );
                for r in 0..sheet.rows.len() {
                    out.push_str("| ");
                    let cells: Vec<String> = (0..sheet.headers.len())
                        .map(|c| eval_sheet_cell(sheet, r, c))
                        .collect();
                    out.push_str(&cells.join(" | "));
                    out.push_str(
                        " |
",
                    );
                }
            }
        }
        out
    }

    pub fn push_snapshot(&mut self) {
        if self
            .history
            .last()
            .is_some_and(|h| h.body == self.body && h.title == self.title)
        {
            return;
        }
        self.history.push(NoteSnapshot {
            saved_at: Utc::now(),
            title: self.title.clone(),
            body: self.body.clone(),
        });
        if self.history.len() > 24 {
            self.history.remove(0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BaseViewMode {
    #[default]
    Table,
    Board,
    Timeline,
    Calendar,
    Gallery,
    List,
    Chart,
    Form,
    Feed,
}

/// Offidia / Notion typed database property kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DbPropKind {
    #[default]
    Text,
    Number,
    Select,
    MultiSelect,
    Status,
    Date,
    Checkbox,
    Url,
    UniqueId,
    Formula,
}

impl DbPropKind {
    pub const ALL: [Self; 10] = [
        Self::Text,
        Self::Number,
        Self::Select,
        Self::MultiSelect,
        Self::Status,
        Self::Date,
        Self::Checkbox,
        Self::Url,
        Self::UniqueId,
        Self::Formula,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Select => "Select",
            Self::MultiSelect => "Multi-Select",
            Self::Status => "Status",
            Self::Date => "Date",
            Self::Checkbox => "Checkbox",
            Self::Url => "URL",
            Self::UniqueId => "Unique ID",
            Self::Formula => "Formula",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Text => "Aa",
            Self::Number => "#",
            Self::Select => "◉",
            Self::MultiSelect => "☰",
            Self::Status => "◐",
            Self::Date => "◷",
            Self::Checkbox => "☑",
            Self::Url => "↗",
            Self::UniqueId => "ID",
            Self::Formula => "∑",
        }
    }
}

/// Offidia / Notion per-column table footer aggregations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DbCalcKind {
    #[default]
    Auto,
    None,
    CountAll,
    CountValues,
    CountEmpty,
    PercentNotEmpty,
    PercentDone,
    Sum,
    Average,
    Median,
    Min,
    Max,
}

impl DbCalcKind {
    pub const ALL: [Self; 11] = [
        Self::Auto,
        Self::CountAll,
        Self::CountValues,
        Self::CountEmpty,
        Self::PercentNotEmpty,
        Self::PercentDone,
        Self::Sum,
        Self::Average,
        Self::Median,
        Self::Min,
        Self::Max,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::None => "None",
            Self::CountAll => "Count all",
            Self::CountValues => "Count values",
            Self::CountEmpty => "Count empty",
            Self::PercentNotEmpty => "% filled",
            Self::PercentDone => "% done",
            Self::Sum => "Sum",
            Self::Average => "Average",
            Self::Median => "Median",
            Self::Min => "Min",
            Self::Max => "Max",
        }
    }
}

/// Offidia-inspired database automation rule (`When trigger -> Run action`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DbAutoTrigger {
    RowAdded,
    StatusChangedTo(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DbAutoAction {
    SetValue { col: String, value: String },
    SetToday { col: String },
    Clear { col: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DbAutomation {
    pub id: Uuid,
    pub name: String,
    #[serde(default = "default_true_flag")]
    pub enabled: bool,
    pub trigger: DbAutoTrigger,
    pub action: DbAutoAction,
}

fn default_true_flag() -> bool {
    true
}

/// Peek mode for opening database rows ("Every Row = a Real Notion Page").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PeekMode {
    #[default]
    Side,
    Center,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeBase {
    pub id: Uuid,
    pub name: String,
    pub view: BaseViewMode,
    pub columns: Vec<String>,
    pub status_options: Vec<String>,
    pub rows: Vec<BTreeMap<String, String>>,
    #[serde(default)]
    pub prop_types: BTreeMap<String, DbPropKind>,
    #[serde(default)]
    pub col_calcs: BTreeMap<String, DbCalcKind>,
    #[serde(default)]
    pub col_formulas: BTreeMap<String, String>,
    #[serde(default)]
    pub unique_id_prefix: String,
    #[serde(default)]
    pub unique_id_next: u32,
    #[serde(default)]
    pub automations: Vec<DbAutomation>,
}

impl Default for KnowledgeBase {
    fn default() -> Self {
        let today = Local::now().date_naive();
        let mut r1 = BTreeMap::new();
        r1.insert("Name".into(), "Exam prep roadmap".into());
        r1.insert("Status".into(), "In Progress".into());
        r1.insert("Priority".into(), "High".into());
        r1.insert("Hours".into(), "6".into());
        r1.insert(
            "Start".into(),
            (today - Duration::days(1)).format("%Y-%m-%d").to_string(),
        );
        r1.insert(
            "Due".into(),
            (today + Duration::days(3)).format("%Y-%m-%d").to_string(),
        );

        let mut r2 = BTreeMap::new();
        r2.insert("Name".into(), "Weekly reading digest".into());
        r2.insert("Status".into(), "Planned".into());
        r2.insert("Priority".into(), "Normal".into());
        r2.insert("Hours".into(), "3".into());
        r2.insert(
            "Start".into(),
            (today + Duration::days(1)).format("%Y-%m-%d").to_string(),
        );
        r2.insert(
            "Due".into(),
            (today + Duration::days(5)).format("%Y-%m-%d").to_string(),
        );

        let mut r3 = BTreeMap::new();
        r3.insert("Name".into(), "Organize project references".into());
        r3.insert("Status".into(), "Done".into());
        r3.insert("Priority".into(), "Low".into());
        r3.insert("Hours".into(), "2".into());
        r3.insert(
            "Start".into(),
            (today - Duration::days(3)).format("%Y-%m-%d").to_string(),
        );
        r3.insert(
            "Due".into(),
            (today - Duration::days(1)).format("%Y-%m-%d").to_string(),
        );

        let mut prop_types = BTreeMap::new();
        prop_types.insert("Name".into(), DbPropKind::Text);
        prop_types.insert("Status".into(), DbPropKind::Status);
        prop_types.insert("Priority".into(), DbPropKind::Select);
        prop_types.insert("Hours".into(), DbPropKind::Number);
        prop_types.insert("Due".into(), DbPropKind::Date);

        let default_auto = DbAutomation {
            id: Uuid::new_v4(),
            name: "Stamp Completed date when Done".into(),
            enabled: true,
            trigger: DbAutoTrigger::StatusChangedTo("Done".into()),
            action: DbAutoAction::SetToday { col: "Due".into() },
        };

        Self {
            id: Uuid::new_v4(),
            name: "Projects & Study".to_owned(),
            view: BaseViewMode::Table,
            columns: vec![
                "Name".into(),
                "Status".into(),
                "Priority".into(),
                "Hours".into(),
                "Due".into(),
            ],
            status_options: vec!["Planned".into(), "In Progress".into(), "Done".into()],
            rows: vec![r1, r2, r3],
            prop_types,
            col_calcs: BTreeMap::new(),
            col_formulas: BTreeMap::new(),
            unique_id_prefix: "NS".into(),
            unique_id_next: 1,
            automations: vec![default_auto],
        }
    }
}

impl KnowledgeBase {
    /// Resolve the typed property kind for a column (inferring sensibly for legacy databases).
    pub fn effective_prop_kind(&self, col: &str) -> DbPropKind {
        if let Some(&k) = self.prop_types.get(col) {
            return k;
        }
        match col.to_ascii_lowercase().as_str() {
            "status" | "state" => DbPropKind::Status,
            "priority" | "category" | "type" => DbPropKind::Select,
            "tags" | "labels" => DbPropKind::MultiSelect,
            "hours" | "points" | "score" | "cost" | "amount" | "price" | "count" => {
                DbPropKind::Number
            }
            "due" | "start" | "date" | "deadline" | "completed" => DbPropKind::Date,
            "done" | "checked" | "complete" | "verified" => DbPropKind::Checkbox,
            "url" | "link" | "website" => DbPropKind::Url,
            "id" | "key" | "ticket" => DbPropKind::UniqueId,
            _ => DbPropKind::Text,
        }
    }

    /// Populate any empty `UniqueId` columns for existing or newly added rows.
    pub fn assign_unique_ids(&mut self) {
        let prefix = if self.unique_id_prefix.trim().is_empty() {
            "NS"
        } else {
            self.unique_id_prefix.trim()
        }
        .to_owned();
        if self.unique_id_next == 0 {
            self.unique_id_next = 1;
        }
        let id_cols: Vec<String> = self
            .columns
            .iter()
            .filter(|c| self.effective_prop_kind(c) == DbPropKind::UniqueId)
            .cloned()
            .collect();
        for col in id_cols {
            for row in &mut self.rows {
                let empty = row.get(&col).is_none_or(|v| v.trim().is_empty());
                if empty {
                    let val = format!("{prefix}-{}", self.unique_id_next);
                    self.unique_id_next = self.unique_id_next.saturating_add(1);
                    row.insert(col.clone(), val);
                }
            }
        }
    }

    /// Evaluate a lightweight Offidia/Notion formula expression for a single row.
    /// Supports `{Column}` references, `if(lhs==rhs, a, b)`, and arithmetic (`+`, `-`, `*`, `/`).
    pub fn eval_row_formula(&self, row: &BTreeMap<String, String>, expr: &str) -> String {
        let raw = expr.trim();
        if raw.is_empty() {
            return String::new();
        }
        let mut expanded = String::with_capacity(raw.len() + 16);
        let bytes = raw.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'{'
                && let Some(rel_end) = raw[i + 1..].find('}')
            {
                let col_name = raw[i + 1..i + 1 + rel_end].trim();
                let val = row.get(col_name).map(|s| s.trim()).unwrap_or("");
                expanded.push_str(val);
                i += rel_end + 2;
                continue;
            }
            if let Some(ch) = raw[i..].chars().next() {
                expanded.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        let exp = expanded.trim();
        if let Some(inner) = exp.strip_prefix("if(").and_then(|s| s.strip_suffix(')')) {
            let parts: Vec<&str> = inner.splitn(3, ',').map(|s| s.trim()).collect();
            if parts.len() == 3 {
                let cond = if let Some((l, r)) = parts[0].split_once("==") {
                    l.trim().eq_ignore_ascii_case(r.trim())
                } else if let Some((l, r)) = parts[0].split_once("!=") {
                    !l.trim().eq_ignore_ascii_case(r.trim())
                } else if let Some((l, r)) = parts[0].split_once(">=") {
                    l.trim()
                        .parse::<f64>()
                        .ok()
                        .zip(r.trim().parse::<f64>().ok())
                        .is_some_and(|(a, b)| a >= b)
                } else if let Some((l, r)) = parts[0].split_once('>') {
                    l.trim()
                        .parse::<f64>()
                        .ok()
                        .zip(r.trim().parse::<f64>().ok())
                        .is_some_and(|(a, b)| a > b)
                } else {
                    !parts[0].is_empty()
                        && !parts[0].eq_ignore_ascii_case("false")
                        && parts[0] != "0"
                };
                return if cond { parts[1] } else { parts[2] }
                    .trim_matches('"')
                    .to_string();
            }
        }
        if let Some(val) = eval_simple_arith(exp) {
            if (val - val.round()).abs() < 1e-6 {
                return format!("{}", val.round() as i64);
            }
            return format!("{val:.2}");
        }
        exp.to_string()
    }

    /// Compute the configured table footer calculation for `col` across `visible_indices`.
    pub fn compute_column_calc(&self, col: &str, visible_indices: &[usize]) -> String {
        let mut kind = self.col_calcs.get(col).copied().unwrap_or(DbCalcKind::Auto);
        if kind == DbCalcKind::None {
            return String::new();
        }
        if kind == DbCalcKind::Auto {
            kind = match self.effective_prop_kind(col) {
                DbPropKind::Status | DbPropKind::Checkbox => DbCalcKind::PercentDone,
                DbPropKind::Number | DbPropKind::Formula => DbCalcKind::Sum,
                _ if col == "Name" => DbCalcKind::CountAll,
                _ => DbCalcKind::CountValues,
            };
        }
        let total = visible_indices.len();
        let cell_val = |ri: usize| -> String {
            if self.effective_prop_kind(col) == DbPropKind::Formula
                && let Some(expr) = self.col_formulas.get(col)
            {
                return self.eval_row_formula(&self.rows[ri], expr);
            }
            self.rows[ri].get(col).cloned().unwrap_or_default()
        };
        match kind {
            DbCalcKind::Auto | DbCalcKind::None => String::new(),
            DbCalcKind::CountAll => format!("COUNT {total}"),
            DbCalcKind::CountValues => {
                let n = visible_indices
                    .iter()
                    .filter(|&&ri| !cell_val(ri).trim().is_empty())
                    .count();
                format!("VALS {n}")
            }
            DbCalcKind::CountEmpty => {
                let n = visible_indices
                    .iter()
                    .filter(|&&ri| cell_val(ri).trim().is_empty())
                    .count();
                format!("EMPTY {n}")
            }
            DbCalcKind::PercentNotEmpty => {
                let n = visible_indices
                    .iter()
                    .filter(|&&ri| !cell_val(ri).trim().is_empty())
                    .count();
                let pct = (n * 100).checked_div(total).unwrap_or(0);
                format!("FILLED {pct}%")
            }
            DbCalcKind::PercentDone => {
                let done_n = visible_indices
                    .iter()
                    .filter(|&&ri| {
                        let v = cell_val(ri);
                        matches!(
                            v.trim().to_ascii_lowercase().as_str(),
                            "done" | "complete" | "completed" | "true" | "1" | "yes"
                        )
                    })
                    .count();
                let pct = (done_n * 100).checked_div(total).unwrap_or(0);
                format!("DONE {pct}%")
            }
            DbCalcKind::Sum
            | DbCalcKind::Average
            | DbCalcKind::Median
            | DbCalcKind::Min
            | DbCalcKind::Max => {
                let mut nums: Vec<f64> = visible_indices
                    .iter()
                    .filter_map(|&ri| cell_val(ri).trim().parse::<f64>().ok())
                    .collect();
                if nums.is_empty() {
                    return String::new();
                }
                nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                match kind {
                    DbCalcKind::Sum => format!("SUM {:.1}", nums.iter().sum::<f64>()),
                    DbCalcKind::Average => {
                        format!("AVG {:.1}", nums.iter().sum::<f64>() / nums.len() as f64)
                    }
                    DbCalcKind::Median => {
                        let mid = nums.len() / 2;
                        let med = if nums.len() % 2 == 1 {
                            nums[mid]
                        } else {
                            (nums[mid - 1] + nums[mid]) * 0.5
                        };
                        format!("MED {:.1}", med)
                    }
                    DbCalcKind::Min => format!("MIN {:.1}", nums[0]),
                    DbCalcKind::Max => format!("MAX {:.1}", nums[nums.len() - 1]),
                    _ => String::new(),
                }
            }
        }
    }

    /// Run matching database automations when a new row is added.
    pub fn run_automations_on_add(&mut self, row_idx: usize, today: NaiveDate) {
        self.assign_unique_ids();
        let actions: Vec<DbAutoAction> = self
            .automations
            .iter()
            .filter(|a| a.enabled && a.trigger == DbAutoTrigger::RowAdded)
            .map(|a| a.action.clone())
            .collect();
        self.apply_auto_actions(row_idx, &actions, today);
    }

    /// Run matching database automations when a row's Status changes.
    pub fn run_automations_on_status(
        &mut self,
        row_idx: usize,
        new_status: &str,
        today: NaiveDate,
    ) {
        let actions: Vec<DbAutoAction> = self
            .automations
            .iter()
            .filter(|a| {
                a.enabled
                    && matches!(&a.trigger, DbAutoTrigger::StatusChangedTo(t) if t.eq_ignore_ascii_case(new_status))
            })
            .map(|a| a.action.clone())
            .collect();
        self.apply_auto_actions(row_idx, &actions, today);
    }

    fn apply_auto_actions(&mut self, row_idx: usize, actions: &[DbAutoAction], today: NaiveDate) {
        let Some(row) = self.rows.get_mut(row_idx) else {
            return;
        };
        let today_str = today.format("%Y-%m-%d").to_string();
        for act in actions {
            match act {
                DbAutoAction::SetValue { col, value } => {
                    row.insert(col.clone(), value.clone());
                }
                DbAutoAction::SetToday { col } => {
                    row.insert(col.clone(), today_str.clone());
                }
                DbAutoAction::Clear { col } => {
                    row.insert(col.clone(), String::new());
                }
            }
        }
    }
}

fn eval_simple_arith(expr: &str) -> Option<f64> {
    let s = expr.trim();
    if let Ok(v) = s.parse::<f64>() {
        return Some(v);
    }
    for op in ['+', '-', '*', '/'] {
        if let Some(pos) = s.rfind(op)
            && pos > 0
            && pos + 1 < s.len()
            && let (Some(a), Some(b)) = (
                eval_simple_arith(&s[..pos]),
                eval_simple_arith(&s[pos + 1..]),
            )
        {
            return match op {
                '+' => Some(a + b),
                '-' => Some(a - b),
                '*' => Some(a * b),
                '/' if b.abs() > 1e-12 => Some(a / b),
                _ => None,
            };
        }
    }
    None
}

/// Expand Offidia-style `@today`, `@tomorrow`, `@yesterday` date chips and `:emoji:` shorthands.
pub fn expand_inline_shorthands(text: &mut String, today: NaiveDate) -> bool {
    let mut changed = false;
    let replacements = [
        ("@today ", format!("◷ {} ", today.format("%Y-%m-%d"))),
        (
            "@tomorrow ",
            format!("◷ {} ", (today + Duration::days(1)).format("%Y-%m-%d")),
        ),
        (
            "@yesterday ",
            format!("◷ {} ", (today - Duration::days(1)).format("%Y-%m-%d")),
        ),
        (":check: ", "✓ ".to_string()),
        (":star: ", "★ ".to_string()),
        (":fire: ", "⚡ ".to_string()),
        (":idea: ", "✦ ".to_string()),
        (":warn: ", "⚑ ".to_string()),
        (":arrow: ", "→ ".to_string()),
        (":done: ", "☑ ".to_string()),
    ];
    for (needle, repl) in replacements {
        if text.contains(needle) {
            *text = text.replace(needle, &repl);
            changed = true;
        }
    }
    changed
}

// =================================================================================================
// OFFLINE PURE-RUST MERMAID FLOWCHART PARSER (Zero JS / Zero WebView — Offidia-inspired!)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MermaidNodeShape {
    Rect,
    Rounded,
    Diamond,
}

#[derive(Clone, Debug)]
pub struct MermaidNode {
    pub id: String,
    pub label: String,
    pub shape: MermaidNodeShape,
    pub layer: usize,
    pub slot: usize,
}

#[derive(Clone, Debug)]
pub struct MermaidEdge {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub directed: bool,
}

#[derive(Clone, Debug)]
pub struct MermaidGraph {
    pub horizontal: bool,
    pub nodes: Vec<MermaidNode>,
    pub edges: Vec<MermaidEdge>,
}

fn parse_mermaid_node_spec(raw: &str) -> (String, Option<(String, MermaidNodeShape)>) {
    let s = raw.trim();
    if let Some(i) = s.find('[')
        && let Some(j) = s.rfind(']')
        && j > i
    {
        return (
            s[..i].trim().to_string(),
            Some((
                s[i + 1..j].trim().trim_matches('"').to_string(),
                MermaidNodeShape::Rect,
            )),
        );
    }
    if let Some(i) = s.find('{')
        && let Some(j) = s.rfind('}')
        && j > i
    {
        return (
            s[..i].trim().to_string(),
            Some((
                s[i + 1..j].trim().trim_matches('"').to_string(),
                MermaidNodeShape::Diamond,
            )),
        );
    }
    if let Some(i) = s.find('(')
        && let Some(j) = s.rfind(')')
        && j > i
    {
        return (
            s[..i].trim().to_string(),
            Some((
                s[i + 1..j].trim().trim_matches('"').to_string(),
                MermaidNodeShape::Rounded,
            )),
        );
    }
    (s.to_string(), None)
}

/// Parse Mermaid `graph TD` / `flowchart LR` diagrams into a layered graph ready for `egui::Painter`.
pub fn parse_mermaid_flowchart(src: &str) -> Option<MermaidGraph> {
    let mut horizontal = false;
    let mut nodes: Vec<MermaidNode> = Vec::new();
    let mut id_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut edges: Vec<MermaidEdge> = Vec::new();

    let mut ensure_node = |raw: &str| -> Option<usize> {
        let (id, spec) = parse_mermaid_node_spec(raw);
        if id.is_empty() {
            return None;
        }
        if let Some(&idx) = id_map.get(&id) {
            if let Some((lbl, shape)) = spec {
                nodes[idx].label = lbl;
                nodes[idx].shape = shape;
            }
            return Some(idx);
        }
        let idx = nodes.len();
        let (label, shape) = spec.unwrap_or_else(|| (id.clone(), MermaidNodeShape::Rect));
        nodes.push(MermaidNode {
            id: id.clone(),
            label,
            shape,
            layer: 0,
            slot: 0,
        });
        id_map.insert(id, idx);
        Some(idx)
    };

    for raw_line in src.lines() {
        for stmt in raw_line.split(';') {
            let line = stmt.trim();
            if line.is_empty()
                || line.starts_with("%%")
                || line.starts_with("subgraph")
                || line == "end"
            {
                continue;
            }
            let low = line.to_ascii_lowercase();
            if low.starts_with("graph ") || low.starts_with("flowchart ") {
                horizontal = low.contains(" lr") || low.contains(" rl");
                continue;
            }
            let (lhs_raw, rhs_raw, directed) = if let Some((a, b)) = line.split_once("-->") {
                (a, b, true)
            } else if let Some((a, b)) = line.split_once("-.->") {
                (a, b, true)
            } else if let Some((a, b)) = line.split_once("==>") {
                (a, b, true)
            } else if let Some((a, b)) = line.split_once("---") {
                (a, b, false)
            } else {
                let _ = ensure_node(line);
                continue;
            };
            let (edge_label, rhs_node) = if let Some(rest) = rhs_raw.trim().strip_prefix('|')
                && let Some((lbl, after)) = rest.split_once('|')
            {
                (lbl.trim().to_string(), after.trim())
            } else {
                (String::new(), rhs_raw.trim())
            };
            if let (Some(u), Some(v)) = (ensure_node(lhs_raw), ensure_node(rhs_node)) {
                edges.push(MermaidEdge {
                    from: u,
                    to: v,
                    label: edge_label,
                    directed,
                });
            }
        }
    }
    if nodes.is_empty() {
        return None;
    }

    for _ in 0..nodes.len().min(16) {
        let mut changed = false;
        for e in &edges {
            if e.from != e.to
                && nodes[e.to].layer <= nodes[e.from].layer
                && nodes[e.from].layer < 12
            {
                nodes[e.to].layer = nodes[e.from].layer + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut layer_counts: BTreeMap<usize, usize> = BTreeMap::new();
    for n in &mut nodes {
        let slot = layer_counts.entry(n.layer).or_insert(0);
        n.slot = *slot;
        *slot += 1;
    }
    Some(MermaidGraph {
        horizontal,
        nodes,
        edges,
    })
}

/// Visual tile content mode inspired by xTiles (`xtiles.app`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TileKind {
    #[default]
    Note,
    Checklist,
    Links,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TileCheckItem {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TileCard {
    pub id: Uuid,
    pub title: String,
    pub column: usize,
    pub tint: CategoryTint,
    pub kind: TileKind,
    pub body: String,
    pub checklist: Vec<TileCheckItem>,
    pub links: Vec<(String, String)>,
    pub collapsed: bool,
}

impl Default for TileCard {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: "Quick Tile".to_owned(),
            column: 0,
            tint: CategoryTint::Sky,
            kind: TileKind::Note,
            body: String::new(),
            checklist: Vec::new(),
            links: Vec::new(),
            collapsed: false,
        }
    }
}

impl TileCard {
    #[inline]
    pub fn checklist_progress(&self) -> f32 {
        if self.checklist.is_empty() {
            return 0.0;
        }
        let done = self.checklist.iter().filter(|i| i.done).count();
        done as f32 / self.checklist.len() as f32
    }
}

/// Curated ready-to-use xTiles board templates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileBoardTemplate {
    FlexiblePlanner,
    ProjectHub,
    AcademicGlowUp,
    WeeklyReview,
}

impl TileBoardTemplate {
    pub const ALL: [Self; 4] = [
        Self::FlexiblePlanner,
        Self::ProjectHub,
        Self::AcademicGlowUp,
        Self::WeeklyReview,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::FlexiblePlanner => "Flexible Planner",
            Self::ProjectHub => "Project Dashboard",
            Self::AcademicGlowUp => "Academic Glow-Up",
            Self::WeeklyReview => "Weekly Review",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TileBoard {
    pub id: Uuid,
    pub name: String,
    pub columns: usize,
    pub tiles: Vec<TileCard>,
}

impl Default for TileBoard {
    fn default() -> Self {
        Self::from_template(TileBoardTemplate::FlexiblePlanner)
    }
}

impl TileBoard {
    pub fn from_template(tpl: TileBoardTemplate) -> Self {
        let mk_chk = |items: &[(&str, bool)]| -> Vec<TileCheckItem> {
            items
                .iter()
                .map(|&(t, d)| TileCheckItem {
                    text: t.to_owned(),
                    done: d,
                })
                .collect()
        };
        let tiles = match tpl {
            TileBoardTemplate::FlexiblePlanner => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Top 3 Priorities".into(),
                    column: 0,
                    tint: CategoryTint::Rose,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Deep work session (45 min)", false),
                        ("Finish key assignment", false),
                        ("Evening reset & plan tomorrow", false),
                    ]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Brain Dump & Ideas".into(),
                    column: 1,
                    tint: CategoryTint::Amber,
                    kind: TileKind::Note,
                    body: "Capture loose thoughts here so they never slip away.
Move any tile across columns anytime."
                        .into(),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Quick Links & Refs".into(),
                    column: 2,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Links,
                    links: vec![
                        ("Weekly Plan".into(), "[[Weekly Plan]]".into()),
                        ("Welcome Guide".into(), "[[Welcome to Knowledge]]".into()),
                    ],
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Wins Today".into(),
                    column: 1,
                    tint: CategoryTint::Mint,
                    kind: TileKind::Note,
                    body: "- Stayed focused during morning block
- Kept workspace clean"
                        .into(),
                    ..Default::default()
                },
            ],
            TileBoardTemplate::ProjectHub => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Milestones".into(),
                    column: 0,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Define scope & deliverables", true),
                        ("Build core prototype", false),
                        ("Polish & ship v0.6", false),
                    ]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Architecture Notes".into(),
                    column: 1,
                    tint: CategoryTint::Lavender,
                    kind: TileKind::Note,
                    body: "Keep decisions crisp, fast, and verifiable.".into(),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Open Questions".into(),
                    column: 2,
                    tint: CategoryTint::Amber,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Benchmark p99 frame time", false),
                        ("Review edge cases", false),
                    ]),
                    ..Default::default()
                },
            ],
            TileBoardTemplate::AcademicGlowUp => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Exam Prep Checklist".into(),
                    column: 0,
                    tint: CategoryTint::Mint,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Condense chapter cheat sheet", false),
                        ("Practice active recall quiz", false),
                        ("Review weak formulas", false),
                    ]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Mnemonics & Bridges".into(),
                    column: 1,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Note,
                    body: "Write intuitive everyday analogies & Eselsbrücken here.".into(),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Study Habits".into(),
                    column: 2,
                    tint: CategoryTint::Rose,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("25m Pomodoro × 3", false),
                        ("Hydrate & stretch break", false),
                    ]),
                    ..Default::default()
                },
            ],
            TileBoardTemplate::WeeklyReview => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: "What Went Well".into(),
                    column: 0,
                    tint: CategoryTint::Mint,
                    kind: TileKind::Note,
                    body: "Highlight 3 wins from this week.".into(),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Next Week Focus".into(),
                    column: 1,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Clear inbox & loose tasks", false),
                        ("Block deep work on Calendar", false),
                    ]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: "Lessons Learned".into(),
                    column: 2,
                    tint: CategoryTint::Lavender,
                    kind: TileKind::Note,
                    body: "One thing to simplify next week.".into(),
                    ..Default::default()
                },
            ],
        };
        Self {
            id: Uuid::new_v4(),
            name: tpl.label().to_owned(),
            columns: 3,
            tiles,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeCanvasCard {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub tint: CategoryTint,
    pub linked_note_id: Option<Uuid>,
}

impl Default for KnowledgeCanvasCard {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: "Idea Card".to_owned(),
            body: String::new(),
            x: 80.0,
            y: 80.0,
            w: 220.0,
            h: 124.0,
            tint: CategoryTint::Sky,
            linked_note_id: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeSpace {
    pub active_section: KnowledgeSection,
    pub calendar_mode: WodayCalendarMode,
    pub calendar_anchor_date: String,
    /// Calendar Card Pro per-category fixed lanes toggle.
    pub calendar_lanes: bool,
    /// Calendar Card Pro collapsible To-Do sidebar beside the Calendar.
    pub calendar_todo_sidebar: bool,
    /// Currently inspected `YYYY-MM-DD` day in Month view.
    pub calendar_selected_day: Option<String>,
    pub categories: Vec<CalendarCategory>,
    pub events: Vec<KnowledgeEvent>,
    /// Luff Notes chronological daily Journal stack (`YYYY-MM-DD` -> Markdown text).
    pub journal_entries: BTreeMap<String, String>,
    pub notes: Vec<KnowledgeNote>,
    pub active_note_id: Option<Uuid>,
    pub tasks: Vec<KnowledgeTask>,
    pub habits: Vec<KnowledgeHabit>,
    pub bases: Vec<KnowledgeBase>,
    pub active_base_id: Option<Uuid>,
    pub tile_boards: Vec<TileBoard>,
    pub active_tile_board_id: Option<Uuid>,
    pub canvas_cards: Vec<KnowledgeCanvasCard>,
    pub canvas_edges: Vec<(Uuid, Uuid)>,
    #[serde(skip)]
    pub dirty: bool,
    #[serde(skip)]
    pub dirty_since: Option<std::time::Instant>,
    #[serde(skip)]
    pub quick_add_input: String,
    #[serde(skip)]
    pub search_query: String,
    /// 0 = Write, 1 = Split (Write + Live Preview), 2 = Preview
    #[serde(skip)]
    pub note_view_mode: u8,
    #[serde(skip)]
    pub new_category_name: String,
    #[serde(skip)]
    pub tile_quick_capture: String,
    #[serde(skip)]
    pub tile_capture_col: usize,
    /// Outline / Docmost / Noura collapsible right-hand inspector pane in Notes.
    #[serde(skip)]
    pub note_inspector_open: bool,
    /// 0 = Outline TOC, 1 = Links & Unlinked Mentions, 2 = Attributes & Info
    #[serde(skip)]
    pub note_inspector_tab: u8,
    /// Trilium-style hoisted subtree root note ID.
    #[serde(skip)]
    pub hoisted_note_id: Option<Uuid>,
    /// Recently visited note IDs (most recent first, Outline/Noura recents).
    #[serde(skip)]
    pub recent_note_ids: Vec<Uuid>,
    #[serde(skip)]
    pub note_tag_draft: String,
    #[serde(skip)]
    pub note_prop_key_draft: String,
    #[serde(skip)]
    pub note_prop_val_draft: String,
    #[serde(skip)]
    pub sidebar_open: bool,
    #[serde(skip)]
    pub quick_find_open: bool,
    #[serde(skip)]
    pub templates_open: bool,
    #[serde(skip)]
    pub trash_open: bool,
    /// Open right-side Notion drawer (`0 = Closed`, `1 = Comments`, `2 = Version History`).
    #[serde(skip)]
    pub page_drawer_mode: u8,
    /// Notion Database Side/Center Peek page ID (Every Row = a Rich Notion Page!).
    #[serde(skip)]
    pub side_peek_note_id: Option<Uuid>,
    /// Peek presentation mode (`Side` drawer vs `Center` modal sheet — Offidia/Notion parity!).
    #[serde(skip)]
    pub peek_mode: PeekMode,
    /// Optional status feedback for Notion ZIP / Obsidian / CSV imports.
    #[serde(skip)]
    pub import_status: Option<String>,
    /// Toggle for the Database Automations & Schema editor bar.
    #[serde(skip)]
    pub db_auto_open: bool,
    #[serde(skip)]
    pub comment_draft: String,
    #[serde(skip)]
    pub db_filter: String,
    #[serde(skip)]
    pub db_new_col: String,
    #[serde(skip)]
    pub db_sort_col: Option<(String, bool)>,
    #[serde(skip)]
    pub db_chart_by: u8,
    #[serde(skip)]
    pub db_form_draft: BTreeMap<String, String>,
    /// Clipboard for Notion Copy & Sync Block (`(group_id, text, details)`).
    #[serde(skip)]
    pub synced_clipboard: Option<(Uuid, String, String)>,
}

impl Default for KnowledgeSpace {
    fn default() -> Self {
        Self::seeded()
    }
}

static KS_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static KS_LATEST_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static KS_SAVED_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl KnowledgeSpace {
    pub fn storage_path() -> PathBuf {
        crate::model::archive::app_data_dir().join("knowledge_space.json")
    }

    pub fn load_or_default() -> Self {
        let p = Self::storage_path();
        if let Ok(raw) = std::fs::read_to_string(&p)
            && let Ok(mut ks) = serde_json::from_str::<KnowledgeSpace>(&raw)
        {
            ks.dirty = false;
            ks.sidebar_open = true;
            if ks.categories.is_empty() {
                ks.categories = Self::default_categories();
            }
            for n in &mut ks.notes {
                n.ensure_blocks();
            }
            return ks;
        }
        Self::seeded()
    }

    pub fn save_async(&mut self) {
        self.dirty = false;
        self.dirty_since = None;
        let path = Self::storage_path();
        let snapshot = self.clone();
        let seq = KS_LATEST_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            let json = match serde_json::to_string(&snapshot) {
                Ok(j) => j,
                Err(e) => {
                    crate::logging::emit(
                        crate::logging::LogLevel::Warn,
                        "knowledge",
                        format_args!("save_async serialize failed: {e}"),
                    );
                    return;
                }
            };
            let _guard = KS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if KS_LATEST_SEQ.load(std::sync::atomic::Ordering::SeqCst) != seq {
                return;
            }
            if let Some(parent) = path.parent()
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                crate::logging::emit(
                    crate::logging::LogLevel::Warn,
                    "knowledge",
                    format_args!("save_async create_dir_all failed: {e}"),
                );
                return;
            }
            let tmp = path.with_extension(format!("json.{seq}.tmp"));
            if let Err(e) = std::fs::write(&tmp, json) {
                let _ = std::fs::remove_file(&tmp);
                crate::logging::emit(
                    crate::logging::LogLevel::Warn,
                    "knowledge",
                    format_args!("save_async write failed: {e}"),
                );
                return;
            }
            if let Err(e) = std::fs::rename(&tmp, &path) {
                let _ = std::fs::remove_file(&tmp);
                crate::logging::emit(
                    crate::logging::LogLevel::Warn,
                    "knowledge",
                    format_args!("save_async rename failed: {e}"),
                );
            } else {
                KS_SAVED_SEQ.store(seq, std::sync::atomic::Ordering::Release);
            }
        });
    }

    /// Synchronously flush pending edits on shutdown so debounced or in-flight writes are never lost.
    pub fn flush_if_dirty_sync(&mut self) {
        let pending_async = KS_SAVED_SEQ.load(std::sync::atomic::Ordering::Acquire)
            < KS_LATEST_SEQ.load(std::sync::atomic::Ordering::Acquire);
        if !self.dirty && !pending_async {
            return;
        }
        self.dirty = false;
        self.dirty_since = None;
        let seq = KS_LATEST_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let path = Self::storage_path();
        let json = match serde_json::to_string(self) {
            Ok(j) => j,
            Err(e) => {
                crate::logging::emit(
                    crate::logging::LogLevel::Warn,
                    "knowledge",
                    format_args!("flush_if_dirty_sync serialize failed: {e}"),
                );
                return;
            }
        };
        let _guard = KS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if KS_LATEST_SEQ.load(std::sync::atomic::Ordering::SeqCst) != seq {
            return;
        }
        if let Some(parent) = path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "knowledge",
                format_args!("flush_if_dirty_sync create_dir_all failed: {e}"),
            );
            return;
        }
        let tmp = path.with_extension("json.exit.tmp");
        if let Err(e) = std::fs::write(&tmp, json) {
            let _ = std::fs::remove_file(&tmp);
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "knowledge",
                format_args!("flush_if_dirty_sync write failed: {e}"),
            );
        } else if let Err(e) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "knowledge",
                format_args!("flush_if_dirty_sync rename failed: {e}"),
            );
        } else {
            KS_SAVED_SEQ.store(seq, std::sync::atomic::Ordering::Release);
        }
    }

    /// Coalesce rapid typing bursts so full-vault JSON serialization runs at most once per 400 ms idle window.
    pub fn maybe_save_debounced(&mut self, now: std::time::Instant) {
        if !self.dirty {
            self.dirty_since = None;
            return;
        }
        let since = *self.dirty_since.get_or_insert(now);
        if now.duration_since(since) >= std::time::Duration::from_millis(400) {
            self.save_async();
        }
    }

    fn default_categories() -> Vec<CalendarCategory> {
        vec![
            CalendarCategory {
                id: Uuid::new_v4(),
                name: "Focus".into(),
                tint: CategoryTint::Sky,
                visible: true,
            },
            CalendarCategory {
                id: Uuid::new_v4(),
                name: "Study".into(),
                tint: CategoryTint::Rose,
                visible: true,
            },
            CalendarCategory {
                id: Uuid::new_v4(),
                name: "Personal".into(),
                tint: CategoryTint::Mint,
                visible: true,
            },
            CalendarCategory {
                id: Uuid::new_v4(),
                name: "Deadlines".into(),
                tint: CategoryTint::Amber,
                visible: true,
            },
            CalendarCategory {
                id: Uuid::new_v4(),
                name: "Routines".into(),
                tint: CategoryTint::Lavender,
                visible: true,
            },
        ]
    }

    pub fn seeded() -> Self {
        let today = Local::now().date_naive();
        let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let cats = Self::default_categories();
        let c_focus = cats[0].id;
        let c_study = cats[1].id;
        let c_personal = cats[2].id;
        let c_deadlines = cats[3].id;
        let c_routines = cats[4].id;

        let base = KnowledgeBase::default();
        let base_id = base.id;
        let welcome_id = Uuid::new_v4();
        let plan_id = Uuid::new_v4();
        let shared_sync_group = Uuid::new_v4();

        let mut callout_intro = NotionBlock::new(
            NotionBlockKind::Callout,
            "100% Notion-parity local workspace — type '/' for 20 block types, open any database row as a rich Side Peek page, or sync blocks live across pages.",
        );
        callout_intro.details = "✦".into();
        callout_intro.tint = Some(CategoryTint::Sky);

        let mut toggle_tips =
            NotionBlock::new(NotionBlockKind::Toggle, "Markdown & keyboard shortcuts");
        toggle_tips.checked = true;
        toggle_tips.details = "# / ## / ### + Space -> Headings · [] + Space -> To-do · - + Space -> Bullet · > + Space -> Quote · --- -> Divider · $$ -> Equation".into();

        let mut synced_banner = NotionBlock::new(
            NotionBlockKind::SyncedBlock,
            "Synced Goal: Edit this block on Welcome OR Weekly Plan — both stay in sync automatically!",
        );
        synced_banner.target_id = Some(shared_sync_group);

        let mut synced_banner_copy = NotionBlock::new(
            NotionBlockKind::SyncedBlock,
            "Synced Goal: Edit this block on Welcome OR Weekly Plan — both stay in sync automatically!",
        );
        synced_banner_copy.target_id = Some(shared_sync_group);

        let mut sub_link = NotionBlock::new(NotionBlockKind::PageLink, "Weekly Plan");
        sub_link.target_id = Some(plan_id);

        let mut inline_db = NotionBlock::new(NotionBlockKind::InlineDatabase, &base.name);
        inline_db.target_id = Some(base_id);

        let mut welcome_note = KnowledgeNote {
            id: welcome_id,
            title: "Welcome to Knowledge".to_owned(),
            folder: "Workspace".to_owned(),
            parent_id: None,
            verified_at: Some(Utc::now()),
            tint: CategoryTint::Sky,
            style: NotePaperStyle::Default,
            pinned: true,
            tags: vec!["workspace".into(), "guide".into()],
            properties: BTreeMap::from([("Status".into(), "Active".into())]),
            icon: "◆".to_owned(),
            cover: NotionCover::Ocean,
            font: NotionPageFont::Sans,
            full_width: false,
            small_text: false,
            locked: false,
            trashed: false,
            blocks: vec![
                callout_intro,
                NotionBlock::new(NotionBlockKind::TableOfContents, ""),
                NotionBlock::new(NotionBlockKind::Heading2, "Getting Started"),
                NotionBlock::new(
                    NotionBlockKind::Todo,
                    "Type '/' in any block for all 20 Notion block commands",
                ),
                NotionBlock::new(
                    NotionBlockKind::Todo,
                    "Hover any block for (+) insert or (⋮⋮) Turn into / Color / Copy & Sync",
                ),
                NotionBlock::new(
                    NotionBlockKind::Todo,
                    "Try all 8 Database views: Table, Board, Timeline, Calendar, Gallery, List, Chart & Form",
                ),
                toggle_tips,
                synced_banner,
                NotionBlock::new(NotionBlockKind::Divider, ""),
                NotionBlock::new(NotionBlockKind::Heading2, "Sub-pages"),
                sub_link,
                NotionBlock::new(NotionBlockKind::Heading2, "Projects & Study"),
                inline_db,
            ],
            comments: vec![PageComment {
                id: Uuid::new_v4(),
                author: "Workspace".into(),
                text: "Tip: Click 'Open ↗' on any database row to edit it in Notion Side Peek!"
                    .into(),
                resolved: false,
                created_at: Utc::now(),
            }],
            body: String::new(),
            sheets: vec![InlineSheet::default()],
            sources: Vec::new(),
            history: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        welcome_note.sync_body_from_blocks();

        let mut plan_note = KnowledgeNote {
            id: plan_id,
            title: "Weekly Plan".to_owned(),
            folder: "Workspace".to_owned(),
            parent_id: Some(welcome_id),
            verified_at: None,
            tint: CategoryTint::Mint,
            style: NotePaperStyle::Default,
            pinned: false,
            tags: vec!["planning".into()],
            properties: BTreeMap::from([("Cycle".into(), "This Week".into())]),
            icon: "◷".to_owned(),
            cover: NotionCover::Forest,
            font: NotionPageFont::Sans,
            full_width: false,
            small_text: false,
            locked: false,
            trashed: false,
            blocks: vec![
                NotionBlock::new(
                    NotionBlockKind::Paragraph,
                    "Linked from [[Welcome to Knowledge]].",
                ),
                synced_banner_copy,
                NotionBlock::new(NotionBlockKind::Heading2, "This Week's Focus"),
                NotionBlock::new(NotionBlockKind::Todo, "Review key topics"),
                NotionBlock::new(NotionBlockKind::Todo, "Finish weekly assignments"),
                NotionBlock::new(NotionBlockKind::Todo, "Clean up workspace tasks"),
            ],
            comments: Vec::new(),
            body: String::new(),
            sheets: Vec::new(),
            sources: Vec::new(),
            history: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        plan_note.sync_body_from_blocks();

        let day_str = |off: i64| {
            (monday + Duration::days(off))
                .format("%Y-%m-%d")
                .to_string()
        };
        let events = vec![
            KnowledgeEvent {
                id: Uuid::new_v4(),
                title: "Weekly planning".into(),
                date: day_str(0),
                all_day: true,
                start_min: 0,
                end_min: 0,
                category_id: c_routines,
                notes: String::new(),
                linked_note_id: Some(plan_id),
            },
            KnowledgeEvent {
                id: Uuid::new_v4(),
                title: "Morning focus block".into(),
                date: day_str(1),
                all_day: false,
                start_min: 8 * 60 + 30,
                end_min: 10 * 60,
                category_id: c_focus,
                notes: String::new(),
                linked_note_id: Some(welcome_id),
            },
            KnowledgeEvent {
                id: Uuid::new_v4(),
                title: "Deep study session".into(),
                date: day_str(2),
                all_day: false,
                start_min: 13 * 60,
                end_min: 16 * 60 + 30,
                category_id: c_study,
                notes: String::new(),
                linked_note_id: None,
            },
            KnowledgeEvent {
                id: Uuid::new_v4(),
                title: "Break & walk".into(),
                date: day_str(2),
                all_day: false,
                start_min: 13 * 60 + 30,
                end_min: 14 * 60 + 45,
                category_id: c_personal,
                notes: String::new(),
                linked_note_id: None,
            },
            KnowledgeEvent {
                id: Uuid::new_v4(),
                title: "Project milestone".into(),
                date: day_str(3),
                all_day: false,
                start_min: 10 * 60,
                end_min: 12 * 60,
                category_id: c_deadlines,
                notes: String::new(),
                linked_note_id: None,
            },
            KnowledgeEvent {
                id: Uuid::new_v4(),
                title: "Review & wrap-up".into(),
                date: day_str(4),
                all_day: false,
                start_min: 15 * 60,
                end_min: 16 * 60 + 30,
                category_id: c_personal,
                notes: String::new(),
                linked_note_id: None,
            },
        ];

        let tasks = vec![
            KnowledgeTask {
                id: Uuid::new_v4(),
                title: "Set up weekly goals".into(),
                done: false,
                due_date: Some(today.format("%Y-%m-%d").to_string()),
                priority: TaskPriority::High,
                tags: vec!["planning".into()],
                linked_note_id: Some(plan_id),
                created_at: Utc::now(),
            },
            KnowledgeTask {
                id: Uuid::new_v4(),
                title: "Try inline calculating Sheet formulas".into(),
                done: false,
                due_date: Some((today + Duration::days(1)).format("%Y-%m-%d").to_string()),
                priority: TaskPriority::Normal,
                tags: vec!["knowledge".into()],
                linked_note_id: Some(welcome_id),
                created_at: Utc::now(),
            },
        ];

        let mut h1 = KnowledgeHabit {
            id: Uuid::new_v4(),
            name: "Deep work (45m)".into(),
            tint: CategoryTint::Sky,
            completed_dates: BTreeSet::new(),
        };
        h1.completed_dates
            .insert((today - Duration::days(1)).format("%Y-%m-%d").to_string());
        h1.completed_dates
            .insert(today.format("%Y-%m-%d").to_string());
        let h2 = KnowledgeHabit {
            id: Uuid::new_v4(),
            name: "Evening review".into(),
            tint: CategoryTint::Mint,
            completed_dates: BTreeSet::new(),
        };

        let board = TileBoard::from_template(TileBoardTemplate::FlexiblePlanner);
        let board_id = board.id;

        let card_a = KnowledgeCanvasCard {
            id: Uuid::new_v4(),
            title: "Core Ideas".into(),
            body: "Standalone spatial thinking board.".into(),
            x: 60.0,
            y: 60.0,
            w: 230.0,
            h: 120.0,
            tint: CategoryTint::Sky,
            linked_note_id: Some(welcome_id),
        };
        let card_b = KnowledgeCanvasCard {
            id: Uuid::new_v4(),
            title: "Weekly Priorities".into(),
            body: "Drag cards freely to cluster concepts.".into(),
            x: 360.0,
            y: 120.0,
            w: 230.0,
            h: 120.0,
            tint: CategoryTint::Mint,
            linked_note_id: Some(plan_id),
        };
        let edges = vec![(card_a.id, card_b.id)];

        let mut journal_entries = BTreeMap::new();
        journal_entries.insert(
            today.format("%Y-%m-%d").to_string(),
            "## Today's Focus

- Capture quick thoughts, lectures, and reflections here.
"
            .to_owned(),
        );
        Self {
            active_section: KnowledgeSection::Notes,
            calendar_mode: WodayCalendarMode::Grid,
            calendar_anchor_date: today.format("%Y-%m-%d").to_string(),
            calendar_lanes: false,
            calendar_todo_sidebar: true,
            calendar_selected_day: Some(today.format("%Y-%m-%d").to_string()),
            categories: cats,
            events,
            journal_entries,
            notes: vec![welcome_note, plan_note],
            active_note_id: Some(welcome_id),
            tasks,
            habits: vec![h1, h2],
            bases: vec![base],
            active_base_id: Some(base_id),
            tile_boards: vec![board],
            active_tile_board_id: Some(board_id),
            canvas_cards: vec![card_a, card_b],
            canvas_edges: edges,
            dirty: false,
            dirty_since: None,
            quick_add_input: String::new(),
            search_query: String::new(),
            note_view_mode: 1,
            peek_mode: PeekMode::default(),
            import_status: None,
            db_auto_open: false,
            new_category_name: String::new(),
            tile_quick_capture: String::new(),
            tile_capture_col: 0,
            note_inspector_open: true,
            note_inspector_tab: 0,
            hoisted_note_id: None,
            recent_note_ids: Vec::new(),
            note_tag_draft: String::new(),
            note_prop_key_draft: String::new(),
            note_prop_val_draft: String::new(),
            sidebar_open: true,
            quick_find_open: false,
            templates_open: false,
            trash_open: false,
            page_drawer_mode: 0,
            side_peek_note_id: None,
            comment_draft: String::new(),
            db_filter: String::new(),
            db_new_col: String::new(),
            db_sort_col: None,
            db_chart_by: 0,
            db_form_draft: BTreeMap::new(),
            synced_clipboard: None,
        }
    }

    /// Count how many live pages contain a SyncedBlock sharing `group_id`.
    pub fn count_synced_instances(&self, group_id: Uuid) -> usize {
        self.notes
            .iter()
            .filter(|n| !n.trashed)
            .flat_map(|n| n.blocks.iter())
            .filter(|b| b.kind == NotionBlockKind::SyncedBlock && b.target_id == Some(group_id))
            .count()
    }

    /// Propagate an edited Synced Block's text/details to every matching instance across all pages.
    pub fn propagate_synced_block(&mut self, group_id: Uuid, text: &str, details: &str) {
        let now = Utc::now();
        for note in &mut self.notes {
            let mut touched = false;
            for b in &mut note.blocks {
                if b.kind == NotionBlockKind::SyncedBlock
                    && b.target_id == Some(group_id)
                    && (b.text != text || b.details != details)
                {
                    b.text = text.to_owned();
                    b.details = details.to_owned();
                    touched = true;
                }
            }
            if touched {
                note.sync_body_from_blocks();
                note.updated_at = now;
            }
        }
        self.dirty = true;
    }

    // Notion "Every Database Row Is a Page": ensures row `row_idx` inside database `db_id`
    // is backed by a real rich `KnowledgeNote` synced with the row's properties, and returns its ID.

    /// Import a `.csv` file as a new 9-view `KnowledgeBase` with inferred property types.
    pub fn import_csv_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<Uuid, String> {
        let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
        let headers: Vec<String> = rdr
            .headers()
            .map_err(|e| format!("CSV header error: {e}"))?
            .iter()
            .map(|h| h.trim().trim_start_matches('\u{feff}').to_string())
            .filter(|h| !h.is_empty())
            .collect();
        if headers.is_empty() {
            return Err("CSV has no columns".into());
        }
        let mut rows: Vec<BTreeMap<String, String>> = Vec::new();
        for rec in rdr.records().flatten() {
            let mut map = BTreeMap::new();
            for (ci, col) in headers.iter().enumerate() {
                if let Some(v) = rec.get(ci) {
                    map.insert(col.clone(), v.trim().to_string());
                }
            }
            if map.values().any(|v| !v.is_empty()) {
                rows.push(map);
            }
        }
        let mut prop_types = BTreeMap::new();
        let mut status_options: Vec<String> = Vec::new();
        for col in &headers {
            let vals: Vec<&str> = rows
                .iter()
                .filter_map(|r| r.get(col).map(|s| s.trim()).filter(|s| !s.is_empty()))
                .collect();
            let kind = if !vals.is_empty() && vals.iter().all(|v| v.parse::<f64>().is_ok()) {
                DbPropKind::Number
            } else if !vals.is_empty()
                && vals.iter().all(|v| {
                    matches!(
                        v.to_ascii_lowercase().as_str(),
                        "true" | "false" | "yes" | "no"
                    )
                })
            {
                DbPropKind::Checkbox
            } else if !vals.is_empty()
                && vals
                    .iter()
                    .all(|v| v.starts_with("http://") || v.starts_with("https://"))
            {
                DbPropKind::Url
            } else if col.eq_ignore_ascii_case("status") {
                for v in &vals {
                    if !status_options.iter().any(|s| s == v) {
                        status_options.push((*v).to_string());
                    }
                }
                DbPropKind::Status
            } else {
                DbPropKind::Text
            };
            prop_types.insert(col.clone(), kind);
        }
        if status_options.is_empty() {
            status_options = vec!["Planned".into(), "In Progress".into(), "Done".into()];
        }
        let mut db = KnowledgeBase {
            id: Uuid::new_v4(),
            name: name.to_string(),
            view: BaseViewMode::Table,
            columns: headers,
            status_options,
            rows,
            prop_types,
            col_calcs: BTreeMap::new(),
            col_formulas: BTreeMap::new(),
            unique_id_prefix: "CSV".into(),
            unique_id_next: 1,
            automations: Vec::new(),
        };
        db.assign_unique_ids();
        let id = db.id;
        self.bases.push(db);
        self.dirty = true;
        Ok(id)
    }

    /// Parse a Markdown document (with optional Obsidian/Notion YAML frontmatter) into a `KnowledgeNote`.
    pub fn import_markdown_note(
        &mut self,
        raw_title: &str,
        md: &str,
        parent_id: Option<Uuid>,
    ) -> Uuid {
        let mut title = strip_notion_uuid_suffix(raw_title);
        let mut tags: Vec<String> = Vec::new();
        let mut properties: BTreeMap<String, String> = BTreeMap::new();
        let mut body_src = md;

        if let Some(after_open) = md
            .strip_prefix("---\n")
            .or_else(|| md.strip_prefix("---\r\n"))
            && let Some(end_idx) = after_open.find("\n---")
        {
            let fm = &after_open[..end_idx];
            body_src = after_open[end_idx + 4..].trim_start_matches(['\r', '\n']);
            for line in fm.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim();
                    let val = v.trim().trim_matches('"').trim_matches('\'');
                    if key.eq_ignore_ascii_case("title") && !val.is_empty() {
                        title = val.to_string();
                    } else if key.eq_ignore_ascii_case("tags") {
                        for t in val.trim_matches(['[', ']']).split(',') {
                            let tc = t.trim().trim_start_matches('#');
                            if !tc.is_empty() && !tags.iter().any(|x| x == tc) {
                                tags.push(tc.to_string());
                            }
                        }
                    } else if !key.is_empty() && !val.is_empty() {
                        properties.insert(key.to_string(), val.to_string());
                    }
                }
            }
        }

        if title.trim().is_empty() {
            title = "Imported Note".to_string();
        }
        let mut note = KnowledgeNote {
            title,
            body: body_src.to_string(),
            parent_id,
            tags,
            properties,
            ..Default::default()
        };
        note.ensure_blocks();
        note.sync_body_from_blocks();
        let id = note.id;
        self.notes.push(note);
        self.dirty = true;
        id
    }

    /// Import a Notion Export `.zip` (Markdown pages + nested folders + CSV databases).
    pub fn import_notion_zip_path(
        &mut self,
        path: &std::path::Path,
    ) -> Result<(usize, usize), String> {
        let f = std::fs::File::open(path).map_err(|e| format!("Cannot open ZIP: {e}"))?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
        let mut folder_pages: BTreeMap<String, Uuid> = BTreeMap::new();
        let mut notes_added = 0usize;
        let mut dbs_added = 0usize;

        let mut names: Vec<String> = (0..zip.len())
            .filter_map(|i| zip.by_index_raw(i).ok().map(|e| e.name().to_string()))
            .collect();
        names.sort();

        for name in names {
            if name.ends_with('/') || name.starts_with("__MACOSX/") {
                continue;
            }
            let low = name.to_ascii_lowercase();
            if !(low.ends_with(".md") || low.ends_with(".markdown") || low.ends_with(".csv")) {
                continue;
            }
            let mut buf = Vec::new();
            if let Ok(entry) = zip.by_name(&name) {
                use std::io::Read as _;
                let _ = entry.take(16 * 1024 * 1024).read_to_end(&mut buf);
            }
            if buf.is_empty() {
                continue;
            }
            let stem = name
                .rsplit('/')
                .next()
                .unwrap_or(&name)
                .rsplit_once('.')
                .map(|(s, _)| s)
                .unwrap_or(&name);
            let clean_title = strip_notion_uuid_suffix(stem);

            if low.ends_with(".csv") {
                if self.import_csv_bytes(&clean_title, &buf).is_ok() {
                    dbs_added += 1;
                }
                continue;
            }

            let mut parent_id: Option<Uuid> = None;
            let parts: Vec<&str> = name.split('/').collect();
            if parts.len() > 1 {
                let mut acc = String::new();
                for dir in &parts[..parts.len() - 1] {
                    if !acc.is_empty() {
                        acc.push('/');
                    }
                    acc.push_str(dir);
                    if let Some(&existing) = folder_pages.get(&acc) {
                        parent_id = Some(existing);
                    } else {
                        let folder_title = strip_notion_uuid_suffix(dir);
                        let pid = self.import_markdown_note(&folder_title, "", parent_id);
                        folder_pages.insert(acc.clone(), pid);
                        parent_id = Some(pid);
                        notes_added += 1;
                    }
                }
            }
            let md = String::from_utf8_lossy(&buf);
            let nid = self.import_markdown_note(&clean_title, &md, parent_id);
            let folder_key = name
                .rsplit_once('.')
                .map(|(s, _)| s.to_string())
                .unwrap_or_default();
            folder_pages.entry(folder_key).or_insert(nid);
            notes_added += 1;
        }
        Ok((notes_added, dbs_added))
    }

    /// Import an Obsidian Vault folder (recursive `.md` notes + `.csv` tables, preserving folders & `[[wikilinks]]`).
    pub fn import_obsidian_folder(
        &mut self,
        root: &std::path::Path,
    ) -> Result<(usize, usize), String> {
        if !root.is_dir() {
            return Err("Selected path is not a folder".into());
        }
        let mut notes_added = 0usize;
        let mut dbs_added = 0usize;
        let mut stack: Vec<(std::path::PathBuf, Option<Uuid>)> = vec![(root.to_path_buf(), None)];
        while let Some((dir, parent_id)) = stack.pop() {
            let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            entries.sort();
            for p in entries {
                let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if fname.starts_with('.') {
                    continue;
                }
                if p.is_dir() {
                    let fid = self.import_markdown_note(fname, "", parent_id);
                    notes_added += 1;
                    stack.push((p, Some(fid)));
                } else if let Some(ext) = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase())
                {
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
                    if (ext == "md" || ext == "markdown")
                        && let Ok(md) = std::fs::read_to_string(&p)
                    {
                        self.import_markdown_note(stem, &md, parent_id);
                        notes_added += 1;
                    } else if ext == "csv"
                        && let Ok(bytes) = std::fs::read(&p)
                        && self.import_csv_bytes(stem, &bytes).is_ok()
                    {
                        dbs_added += 1;
                    }
                }
            }
        }
        Ok((notes_added, dbs_added))
    }

    pub fn open_or_create_row_page(&mut self, db_id: Uuid, row_idx: usize) -> Option<Uuid> {
        let bi = self.bases.iter().position(|b| b.id == db_id)?;
        let row = self.bases[bi].rows.get(row_idx)?.clone();
        if let Some(pid_str) = row.get("_page_id")
            && let Ok(pid) = Uuid::parse_str(pid_str)
            && self.notes.iter().any(|n| n.id == pid && !n.trashed)
        {
            return Some(pid);
        }
        let db_name = self.bases[bi].name.clone();
        let title = row
            .get("Name")
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| "Untitled Item".into());
        let mut props = BTreeMap::new();
        for (k, v) in &row {
            if !k.starts_with('_') && k != "Name" && !v.trim().is_empty() {
                props.insert(k.clone(), v.clone());
            }
        }
        let mut n = KnowledgeNote::default();
        n.title = title;
        n.folder = db_name;
        n.icon = "▤".into();
        n.cover = NotionCover::Slate;
        n.properties = props;
        n.blocks = vec![
            NotionBlock::new(NotionBlockKind::Heading2, "Notes & Details"),
            NotionBlock::new(NotionBlockKind::Paragraph, ""),
            NotionBlock::new(NotionBlockKind::Heading3, "Checklist"),
            NotionBlock::new(NotionBlockKind::Todo, "Define next step"),
        ];
        n.sync_body_from_blocks();
        let pid = n.id;
        self.notes.push(n);
        if let Some(r_mut) = self.bases[bi].rows.get_mut(row_idx) {
            r_mut.insert("_page_id".into(), pid.to_string());
        }
        self.dirty = true;
        Some(pid)
    }

    /// Record a visited note at the front of `recent_note_ids` (deduped, max 6).
    pub fn record_recent_note(&mut self, id: Uuid) {
        self.recent_note_ids.retain(|&x| x != id);
        self.recent_note_ids.insert(0, id);
        self.recent_note_ids.truncate(6);
    }

    /// BookStack / Docmost ancestor breadcrumb chain from root down to `id` (cycle-safe).
    pub fn note_breadcrumbs(&self, id: Uuid) -> Vec<(Uuid, String)> {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        let mut guard = 0usize;
        while let Some(nid) = cur {
            if guard >= 12 || chain.iter().any(|(x, _)| *x == nid) {
                break;
            }
            guard += 1;
            if let Some(n) = self.notes.iter().find(|n| n.id == nid) {
                chain.push((n.id, n.title.clone()));
                cur = n.parent_id;
            } else {
                break;
            }
        }
        chain.reverse();
        chain
    }

    /// Noura `link_report.rs`-inspired unlinked mention finder: locates other notes whose body
    /// mentions `target_id`'s title in plain text without `[[...]]` brackets.
    pub fn unlinked_mentions(&self, target_id: Uuid) -> Vec<(Uuid, String, String)> {
        let Some(target) = self.notes.iter().find(|n| n.id == target_id) else {
            return Vec::new();
        };
        let needle_raw = target.title.trim();
        if needle_raw.len() < 3 {
            return Vec::new();
        }
        let needle = needle_raw.to_ascii_lowercase();
        let bracketed = format!("[[{needle}");
        let mut out = Vec::new();
        for note in &self.notes {
            if note.id == target_id {
                continue;
            }
            let lower = note.body.to_ascii_lowercase();
            // Skip notes that already explicitly link to the target
            if lower.contains(&bracketed) {
                continue;
            }
            if let Some(pos) = lower.find(&needle) {
                // Extract clean single-line snippet around the mention
                let line = note
                    .body
                    .lines()
                    .find(|l| l.to_ascii_lowercase().contains(&needle))
                    .unwrap_or("")
                    .trim();
                let snippet: String = line.chars().take(72).collect();
                let _ = pos;
                out.push((note.id, note.title.clone(), snippet));
            }
        }
        out
    }

    /// Convert the first unlinked plain-text mention of `target_title` inside `source_id`
    /// into an explicit `[[target_title]]` wikilink.
    pub fn link_mention_in_note(&mut self, source_id: Uuid, target_title: &str) -> bool {
        let needle = target_title.trim().to_ascii_lowercase();
        if needle.len() < 3 {
            return false;
        }
        let Some(note) = self.notes.iter_mut().find(|n| n.id == source_id) else {
            return false;
        };
        let lower = note.body.to_ascii_lowercase();
        let Some(pos) = lower.find(&needle) else {
            return false;
        };
        let end = pos + target_title.trim().len();
        if !note.body.is_char_boundary(pos) || !note.body.is_char_boundary(end) {
            return false;
        }
        let replacement = format!("[[{}]]", target_title.trim());
        note.body.replace_range(pos..end, &replacement);
        note.updated_at = Utc::now();
        self.dirty = true;
        true
    }

    pub fn quick_add_task(&mut self, raw: &str, today: NaiveDate) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut title_parts = Vec::new();
        let mut tags = Vec::new();
        let mut priority = TaskPriority::Normal;
        let mut due_date: Option<String> = None;

        for tok in trimmed.split_whitespace() {
            if let Some(tag) = tok.strip_prefix('#') {
                if !tag.is_empty() {
                    tags.push(tag.to_ascii_lowercase());
                }
            } else if tok.eq_ignore_ascii_case("!high") || tok == "!!!" {
                priority = TaskPriority::High;
            } else if tok.eq_ignore_ascii_case("!low") {
                priority = TaskPriority::Low;
            } else if tok.eq_ignore_ascii_case("@today") {
                due_date = Some(today.format("%Y-%m-%d").to_string());
            } else if tok.eq_ignore_ascii_case("@tomorrow") {
                due_date = Some((today + Duration::days(1)).format("%Y-%m-%d").to_string());
            } else if let Some(date_tok) = tok.strip_prefix('@')
                && NaiveDate::parse_from_str(date_tok, "%Y-%m-%d").is_ok()
            {
                due_date = Some(date_tok.to_owned());
            } else {
                title_parts.push(tok);
            }
        }
        let title = title_parts.join(" ");
        if title.is_empty() {
            return false;
        }
        self.tasks.insert(
            0,
            KnowledgeTask {
                id: Uuid::new_v4(),
                title,
                done: false,
                due_date,
                priority,
                tags,
                linked_note_id: None,
                created_at: Utc::now(),
            },
        );
        self.dirty = true;
        true
    }

    pub fn export_calendar_ics(&self) -> String {
        let mut out = String::from(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//NoteTypeSys//Knowledge Calendar//EN\r\n",
        );
        for ev in &self.events {
            let d = ev.date.replace('-', "");
            out.push_str("BEGIN:VEVENT\r\n");
            out.push_str(&format!("UID:{}@notesys.knowledge\r\n", ev.id));
            if ev.all_day {
                out.push_str(&format!("DTSTART;VALUE=DATE:{d}\r\n"));
            } else {
                let (sh, sm) = (ev.start_min / 60, ev.start_min % 60);
                let (eh, em) = (ev.end_min / 60, ev.end_min % 60);
                out.push_str(&format!("DTSTART:{d}T{sh:02}{sm:02}00\r\n"));
                out.push_str(&format!("DTEND:{d}T{eh:02}{em:02}00\r\n"));
            }
            let safe_title = ev.title.replace(['\r', '\n'], " ");
            out.push_str(&format!("SUMMARY:{safe_title}\r\n"));
            out.push_str("END:VEVENT\r\n");
        }
        out.push_str("END:VCALENDAR\r\n");
        out
    }

    /// Parse RFC 5545 `.ics` `VEVENT` blocks into standalone Knowledge Calendar events.
    pub fn import_calendar_ics(&mut self, raw: &str) -> usize {
        let default_cat = self
            .categories
            .first()
            .map(|c| c.id)
            .unwrap_or_else(Uuid::nil);
        let unfolded = raw
            .replace("\r\n", "\n")
            .replace("\n ", "")
            .replace("\n\t", "");
        let mut in_ev = false;
        let mut title = String::new();
        let mut notes = String::new();
        let mut date = String::new();
        let mut all_day = true;
        let mut start_min = 9 * 60u16;
        let mut end_min = 10 * 60u16;
        let mut added = 0usize;

        let unescape_ics = |s: &str| -> String {
            s.replace("\\n", "\n")
                .replace("\\N", "\n")
                .replace("\\,", ",")
                .replace("\\;", ";")
                .replace("\\\\", "\\")
                .trim()
                .to_owned()
        };

        let parse_dt = |val: &str| -> Option<(String, bool, u16)> {
            let trimmed = val.trim();
            let is_utc = trimmed.ends_with('Z');
            let v = trimmed.trim_end_matches('Z');
            if v.is_ascii() && v.len() >= 8 {
                let d = format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8]);
                if let Ok(nd) = NaiveDate::parse_from_str(&d, "%Y-%m-%d") {
                    if let Some((_, tpart)) = v.split_once('T')
                        && tpart.is_ascii()
                        && tpart.len() >= 4
                        && let (Ok(hh), Ok(mm)) =
                            (tpart[0..2].parse::<u16>(), tpart[2..4].parse::<u16>())
                    {
                        let ss = tpart
                            .get(4..6)
                            .and_then(|s| s.parse::<u16>().ok())
                            .unwrap_or(0)
                            .min(59);
                        if is_utc
                            && let Some(nt) = chrono::NaiveTime::from_hms_opt(
                                hh.min(23) as u32,
                                mm.min(59) as u32,
                                ss as u32,
                            )
                        {
                            let utc_dt =
                                DateTime::<Utc>::from_naive_utc_and_offset(nd.and_time(nt), Utc);
                            let local_dt = utc_dt.with_timezone(&chrono::Local);
                            let ld = local_dt.date_naive().format("%Y-%m-%d").to_string();
                            let lm = (chrono::Timelike::hour(&local_dt) as u16) * 60
                                + chrono::Timelike::minute(&local_dt) as u16;
                            return Some((ld, false, lm));
                        }
                        return Some((d, false, (hh.min(23)) * 60 + mm.min(59)));
                    }
                    return Some((d, true, 0));
                }
            }
            None
        };

        let mut seen: rustc_hash::FxHashSet<(String, String, u16, bool)> = self
            .events
            .iter()
            .map(|e| (e.title.clone(), e.date.clone(), e.start_min, e.all_day))
            .collect();

        for line in unfolded.lines() {
            let l = line.trim();
            if l == "BEGIN:VEVENT" {
                in_ev = true;
                title.clear();
                notes.clear();
                date.clear();
                all_day = true;
                start_min = 9 * 60;
                end_min = 10 * 60;
            } else if l == "END:VEVENT" && in_ev {
                in_ev = false;
                if !title.is_empty() && !date.is_empty() {
                    let dedup_key = (title.clone(), date.clone(), start_min, all_day);
                    if seen.insert(dedup_key) {
                        self.events.push(KnowledgeEvent {
                            id: Uuid::new_v4(),
                            title: title.clone(),
                            date: date.clone(),
                            all_day,
                            start_min,
                            end_min: end_min.max(start_min.saturating_add(15)),
                            category_id: default_cat,
                            notes: notes.clone(),
                            linked_note_id: None,
                        });
                        added += 1;
                    }
                }
            } else if in_ev && let Some((prop, val)) = l.split_once(':') {
                let pname = prop.split(';').next().unwrap_or(prop);
                match pname {
                    "SUMMARY" => title = unescape_ics(val),
                    "LOCATION" => {
                        let loc = unescape_ics(val);
                        if !loc.is_empty() {
                            if !notes.is_empty() {
                                notes.push('\n');
                            }
                            notes.push_str(&format!("Location: {loc}"));
                        }
                    }
                    "DESCRIPTION" => {
                        let desc = unescape_ics(val);
                        if !desc.is_empty() {
                            if !notes.is_empty() {
                                notes.push('\n');
                            }
                            notes.push_str(&desc);
                        }
                    }
                    "DTSTART" => {
                        if let Some((d, ad, sm)) = parse_dt(val) {
                            date = d;
                            all_day = ad;
                            start_min = sm;
                            end_min = sm.saturating_add(60).min(23 * 60 + 45);
                        }
                    }
                    "DTEND" => {
                        if let Some((_d, ad, em)) = parse_dt(val)
                            && !ad
                        {
                            end_min = em;
                        }
                    }
                    _ => {}
                }
            }
        }
        if added > 0 {
            self.dirty = true;
        }
        added
    }
}

pub fn eval_sheet_cell(sheet: &InlineSheet, row_idx: usize, col_idx: usize) -> String {
    let raw = sheet
        .rows
        .get(row_idx)
        .and_then(|r| r.get(col_idx))
        .map(|s| s.trim())
        .unwrap_or("");
    let Some(expr) = raw.strip_prefix('=') else {
        return raw.to_owned();
    };
    let upper = expr.trim().to_ascii_uppercase();
    let (func, arg) =
        if let Some(inner) = upper.strip_prefix("SUM(").and_then(|s| s.strip_suffix(')')) {
            ("SUM", inner)
        } else if let Some(inner) = upper.strip_prefix("AVG(").and_then(|s| s.strip_suffix(')')) {
            ("AVG", inner)
        } else if let Some(inner) = upper.strip_prefix("MIN(").and_then(|s| s.strip_suffix(')')) {
            ("MIN", inner)
        } else if let Some(inner) = upper.strip_prefix("MAX(").and_then(|s| s.strip_suffix(')')) {
            ("MAX", inner)
        } else if let Some(inner) = upper
            .strip_prefix("COUNT(")
            .and_then(|s| s.strip_suffix(')'))
        {
            ("COUNT", inner)
        } else {
            return raw.to_owned();
        };

    let parse_ref = |tok: &str| -> Option<(usize, usize)> {
        let tok = tok.trim();
        let mut col = 0usize;
        let mut split = 0usize;
        for (i, b) in tok.bytes().enumerate() {
            if b.is_ascii_uppercase() {
                col = col * 26 + (b - b'A' + 1) as usize;
                split = i + 1;
            } else {
                break;
            }
        }
        if split == 0 {
            return None;
        }
        let row_1: usize = tok[split..].parse().ok()?;
        (row_1 >= 1).then_some((row_1 - 1, col - 1))
    };

    let mut nums = Vec::new();
    if let Some((a, b)) = arg.split_once(':')
        && let (Some((r0, c0)), Some((r1, c1))) = (parse_ref(a), parse_ref(b))
    {
        let (ra, rb) = (r0.min(r1), r0.max(r1));
        let (ca, cb) = (c0.min(c1), c0.max(c1));
        for r in ra..=rb {
            for c in ca..=cb {
                if r == row_idx && c == col_idx {
                    continue;
                }
                if let Some(cell) = sheet.rows.get(r).and_then(|row| row.get(c))
                    && let Ok(v) = cell
                        .trim()
                        .trim_start_matches(['$', '€', '£'])
                        .replace(',', "")
                        .parse::<f64>()
                {
                    nums.push(v);
                }
            }
        }
    }
    let val = match func {
        "SUM" => nums.iter().sum::<f64>(),
        "AVG" => {
            if nums.is_empty() {
                0.0
            } else {
                nums.iter().sum::<f64>() / nums.len() as f64
            }
        }
        "MIN" => nums.iter().copied().fold(f64::INFINITY, f64::min),
        "MAX" => nums.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "COUNT" => nums.len() as f64,
        _ => 0.0,
    };
    if !val.is_finite() {
        return "0".to_owned();
    }
    if (val - val.round()).abs() < 1e-6 {
        format!("{}", val.round() as i64)
    } else {
        format!("{val:.2}")
    }
}

pub fn compute_day_overlap_lanes(events: &[(usize, u16, u16)]) -> Vec<(usize, usize, usize)> {
    let mut sorted: Vec<(usize, u16, u16)> = events.to_vec();
    sorted.sort_by_key(|&(idx, s, e)| (s, e, idx));
    let mut lane_ends: Vec<u16> = Vec::new();
    let mut assigned: Vec<(usize, u16, u16, usize)> = Vec::with_capacity(sorted.len());

    for (orig_idx, start, end) in sorted {
        let end = end.max(start.saturating_add(15));
        let mut chosen = None;
        for (li, le) in lane_ends.iter_mut().enumerate() {
            if *le <= start {
                *le = end;
                chosen = Some(li);
                break;
            }
        }
        let lane = match chosen {
            Some(li) => li,
            None => {
                lane_ends.push(end);
                lane_ends.len() - 1
            }
        };
        assigned.push((orig_idx, start, end, lane));
    }

    let mut out = Vec::with_capacity(assigned.len());
    for &(orig_idx, start, end, lane) in &assigned {
        let mut max_lane = lane;
        for &(_, os, oe, ol) in &assigned {
            if os < end && oe > start {
                max_lane = max_lane.max(ol);
            }
        }
        out.push((orig_idx, lane, max_lane + 1));
    }
    out
}

/// Return the 42 dates (6 Monday-start weeks) covering the calendar month of `anchor`
/// (Calendar Card Pro 6-week wall calendar layout).
pub fn month_grid_dates(anchor: NaiveDate) -> Vec<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(anchor.year(), anchor.month(), 1).unwrap_or(anchor);
    let lead = first.weekday().num_days_from_monday() as i64;
    let start = first - Duration::days(lead);
    (0..42).map(|i| start + Duration::days(i)).collect()
}

/// Snap a minute-of-day value cleanly to 15-minute increments within `0..=1425`.
#[inline]
pub fn snap_minutes_15(mins: u16) -> u16 {
    let rounded = ((mins as u32 + 7) / 15) * 15;
    rounded.min(23 * 60 + 45) as u16
}

/// Strip Notion's trailing 32-hex export UUID suffix (e.g. `"Project Hub 9f3a...e12"` -> `"Project Hub"`).
fn strip_notion_uuid_suffix(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((prefix, last)) = trimmed.rsplit_once(' ')
        && last.len() == 32
        && last.chars().all(|c| c.is_ascii_hexdigit())
    {
        return prefix.trim().to_string();
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn month_grid_has_42_monday_aligned_days_and_15m_snapping_works() {
        let oct = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let grid = month_grid_dates(oct);
        assert_eq!(grid.len(), 42);
        assert_eq!(grid[0].weekday(), chrono::Weekday::Mon);
        assert_eq!(snap_minutes_15(548), 555);
        assert_eq!(snap_minutes_15(547), 540);
        assert_eq!(NotePaperStyle::ALL.len(), 9);
        let src = NoteSource {
            id: Uuid::new_v4(),
            author: "K. West".into(),
            title: "Sound Design Notes".into(),
            year: "2026".into(),
            url: String::new(),
        };
        assert_eq!(
            src.format_reference(),
            "K. West · (2026) · \"Sound Design Notes\""
        );
    }
    use super::*;

    #[test]
    fn quick_add_parses_tags_priority_and_dates() {
        let mut ks = KnowledgeSpace::seeded();
        let today = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        assert!(ks.quick_add_task("Finish physics lab #school #physics !high @tomorrow", today));
        let t = &ks.tasks[0];
        assert_eq!(t.title, "Finish physics lab");
        assert_eq!(t.priority, TaskPriority::High);
        assert_eq!(t.due_date.as_deref(), Some("2026-10-13"));
        assert_eq!(t.tags, vec!["school", "physics"]);
    }

    #[test]
    fn inline_sheet_evaluates_sum_avg_and_count() {
        let sheet = InlineSheet::default();
        assert_eq!(eval_sheet_cell(&sheet, 2, 1), "36");
        assert_eq!(eval_sheet_cell(&sheet, 2, 2), "38");
    }

    #[test]
    fn overlap_lanes_place_concurrent_events_side_by_side() {
        let lanes = compute_day_overlap_lanes(&[(0, 780, 1050), (1, 810, 900), (2, 1110, 1170)]);
        let by_id = |id: usize| lanes.iter().find(|x| x.0 == id).copied().unwrap();
        assert_eq!(by_id(0).2, 2);
        assert_eq!(by_id(1).2, 2);
        assert_ne!(by_id(0).1, by_id(1).1);
        assert_eq!(by_id(2).2, 1);
    }

    #[test]
    fn xtiles_templates_and_checklist_progress_work() {
        for tpl in TileBoardTemplate::ALL {
            let b = TileBoard::from_template(tpl);
            assert!(!b.tiles.is_empty());
        }
        let mut card = TileCard {
            kind: TileKind::Checklist,
            checklist: vec![
                TileCheckItem {
                    text: "A".into(),
                    done: true,
                },
                TileCheckItem {
                    text: "B".into(),
                    done: false,
                },
            ],
            ..Default::default()
        };
        assert!((card.checklist_progress() - 0.5).abs() < 1e-6);
        card.checklist[1].done = true;
        assert!((card.checklist_progress() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn outline_toc_bookstack_breadcrumbs_and_noura_mentions_work() {
        let mut ks = KnowledgeSpace::seeded();
        let root_id = ks.notes[0].id;
        let child_id = ks.notes[1].id;
        let bc = ks.note_breadcrumbs(child_id);
        assert_eq!(bc.len(), 2);
        assert_eq!(bc[0].0, root_id);
        assert_eq!(bc[1].0, child_id);

        let mut mentioner = KnowledgeNote::default();
        mentioner.title = "Sprint Log".into();
        mentioner.body = "# Sprint
## Goals
Remember to check Weekly Plan before Friday."
            .into();
        let m_id = mentioner.id;
        ks.notes.push(mentioner);

        assert_eq!(
            ks.notes.last().unwrap().headings(),
            vec![(1, "Sprint".into()), (2, "Goals".into())]
        );
        let mentions = ks.unlinked_mentions(child_id);
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].0, m_id);

        assert!(ks.link_mention_in_note(m_id, "Weekly Plan"));
        assert!(ks.unlinked_mentions(child_id).is_empty());
        assert!(
            ks.notes
                .iter()
                .find(|n| n.id == m_id)
                .unwrap()
                .body
                .contains("[[Weekly Plan]]")
        );
    }

    #[test]
    fn notion_synced_blocks_row_pages_and_templates_work() {
        let mut ks = KnowledgeSpace::seeded();
        let group_id = ks.notes[0]
            .blocks
            .iter()
            .find(|b| b.kind == NotionBlockKind::SyncedBlock)
            .and_then(|b| b.target_id)
            .expect("seeded synced block");
        assert_eq!(ks.count_synced_instances(group_id), 2);
        ks.propagate_synced_block(group_id, "Updated across workspace!", "");
        assert!(ks.notes[1].body.contains("Updated across workspace!"));

        let db_id = ks.bases[0].id;
        let row_page_id = ks.open_or_create_row_page(db_id, 0).expect("row page");
        assert_eq!(ks.open_or_create_row_page(db_id, 0), Some(row_page_id));
        assert!(ks.notes.iter().any(|n| n.id == row_page_id));

        let tpl = KnowledgeNote::from_notion_template(NotionTemplate::ClassNotes);
        assert!(
            tpl.blocks
                .iter()
                .any(|b| b.kind == NotionBlockKind::TableOfContents)
        );
        assert!(
            tpl.blocks
                .iter()
                .any(|b| b.kind == NotionBlockKind::Equation)
        );
    }

    #[test]
    fn offidia_db_formulas_calcs_automations_and_mermaid_work() {
        let mut db = KnowledgeBase::default();
        db.prop_types.insert("Score".into(), DbPropKind::Formula);
        db.col_formulas
            .insert("Score".into(), "{Hours} * 10".into());
        db.columns.push("Score".into());
        assert_eq!(db.eval_row_formula(&db.rows[0], "{Hours} * 10"), "60");
        assert_eq!(
            db.eval_row_formula(&db.rows[2], "if({Status}==Done, 100, 0)"),
            "100"
        );
        db.col_calcs.insert("Hours".into(), DbCalcKind::Average);
        let vis = vec![0, 1, 2];
        assert!(db.compute_column_calc("Hours", &vis).starts_with("AVG "));

        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        db.run_automations_on_status(0, "Done", today);
        assert_eq!(
            db.rows[0].get("Due").map(|s| s.as_str()),
            Some("2026-12-15")
        );

        let g = parse_mermaid_flowchart("graph TD\nA[Start] --> B{Check}\nB -->|Yes| C(Done)\n")
            .expect("parsed");
        assert_eq!(g.nodes.len(), 3);
        assert_eq!(g.edges.len(), 2);
        assert_eq!(g.edges[1].label, "Yes");

        let mut s = "Meet @today :check: ".to_string();
        assert!(expand_inline_shorthands(&mut s, today));
        assert!(s.contains("2026-12-15") && s.contains("✓"));
    }

    #[test]
    fn offidia_csv_and_markdown_importers_preserve_structure() {
        let mut ks = KnowledgeSpace::seeded();
        let db_id = ks
            .import_csv_bytes("Grades", b"Name,Hours,Status\nMath,4,Done\nBio,2,Planned\n")
            .unwrap();
        let db = ks.bases.iter().find(|b| b.id == db_id).unwrap();
        assert_eq!(db.rows.len(), 2);
        assert_eq!(db.effective_prop_kind("Hours"), DbPropKind::Number);

        let nid = ks.import_markdown_note(
            "French Notes 0123456789abcdef0123456789abcdef",
            "---\ntags: [school, french]\nCourse: 5m\n---\n# Acte IV\n- [ ] Review [[Kaliayev]]\n",
            None,
        );
        let note = ks.notes.iter().find(|n| n.id == nid).unwrap();
        assert_eq!(note.title, "French Notes");
        assert_eq!(note.tags, vec!["school", "french"]);
        assert_eq!(
            note.properties.get("Course").map(|s| s.as_str()),
            Some("5m")
        );
    }
}
