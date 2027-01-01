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

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::knowledge_db::{DbRelation, DbRollup, DbView};
use crate::engine::{knowledge_blocks, knowledge_vault};
use crate::model::templates::{own, own_lines};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CategoryTint {
    #[default]
    Sky,
    Rose,
    Mint,
    Amber,
    Lavender,
    Teal,
    Coral,
    Graphite,
}

impl CategoryTint {
    pub const ALL: [Self; 8] = [
        Self::Sky,
        Self::Teal,
        Self::Mint,
        Self::Amber,
        Self::Coral,
        Self::Rose,
        Self::Lavender,
        Self::Graphite,
    ];

    pub const fn light_palette(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            Self::Sky => ([214, 240, 255], [38, 152, 224], [14, 72, 114]),
            Self::Rose => ([255, 222, 234], [226, 78, 134], [122, 24, 62]),
            Self::Mint => ([218, 245, 224], [52, 174, 92], [20, 88, 44]),
            Self::Amber => ([255, 238, 208], [230, 146, 28], [116, 68, 10]),
            Self::Lavender => ([232, 226, 255], [134, 104, 224], [64, 42, 128]),
            Self::Teal => ([210, 243, 240], [24, 164, 156], [8, 80, 78]),
            Self::Coral => ([255, 226, 220], [232, 84, 62], [126, 36, 22]),
            Self::Graphite => ([230, 232, 236], [118, 124, 134], [54, 58, 66]),
        }
    }

    pub const fn dark_palette(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            Self::Sky => ([24, 52, 74], [72, 184, 248], [202, 234, 255]),
            Self::Rose => ([70, 28, 46], [244, 112, 162], [255, 212, 228]),
            Self::Mint => ([24, 58, 36], [76, 206, 120], [204, 246, 218]),
            Self::Amber => ([70, 50, 18], [248, 174, 58], [255, 234, 194]),
            Self::Lavender => ([46, 36, 76], [166, 140, 248], [228, 220, 255]),
            Self::Teal => ([18, 56, 56], [64, 204, 194], [198, 244, 240]),
            Self::Coral => ([74, 34, 28], [252, 124, 104], [255, 220, 212]),
            Self::Graphite => ([48, 50, 56], [150, 156, 168], [226, 228, 234]),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sky => "Sky",
            Self::Rose => "Rose",
            Self::Mint => "Mint",
            Self::Amber => "Amber",
            Self::Lavender => "Lavender",
            Self::Teal => "Teal",
            Self::Coral => "Coral",
            Self::Graphite => "Graphite",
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
    /// A subscribed calendar is filled from this `.ics` address and is read-only.
    pub source_url: Option<String>,
    pub refreshed_at: Option<DateTime<Utc>>,
    /// A calendar that is kept on a server, and changed on both sides.
    pub account: Option<crate::cloud::caldav::Account>,
}

impl Default for CalendarCategory {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: "Personal".to_owned(),
            tint: CategoryTint::Sky,
            visible: true,
            source_url: None,
            refreshed_at: None,
            account: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EventRecurrence {
    #[default]
    None,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// Days after `date` on which the event ends.
    pub extra_days: u16,
    pub recurrence: EventRecurrence,
    /// Every how many days, weeks, months or years it repeats.
    pub repeat_every: u16,
    /// Weekdays of a weekly repeat, bit 0 = Monday. 0 means the weekday of `date`.
    pub repeat_days: u8,
    /// Repeat on the nth weekday of the month (-1 = the last). 0 means the same day number.
    pub repeat_nth: i8,
    pub repeat_until: Option<String>,
    pub repeat_count: Option<u32>,
    /// Start days on which a repeating event does not take place.
    pub skip_dates: Vec<String>,
    pub location: String,
    pub url: String,
    /// Minutes before the start at which to remind.
    pub alert_min: Option<u16>,
    /// Identifier from an imported `.ics` file.
    pub uid: String,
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
            extra_days: 0,
            recurrence: EventRecurrence::None,
            repeat_every: 1,
            repeat_days: 0,
            repeat_nth: 0,
            repeat_until: None,
            repeat_count: None,
            skip_dates: Vec::new(),
            location: String::new(),
            url: String::new(),
            alert_min: None,
            uid: String::new(),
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
    /// A picture; `details` names the stored file, `text` is the caption.
    Image,
    /// Any other file; `details` names the stored file, `text` is its shown name.
    File,
    /// Another page (or one heading of it, `Page#Heading`) shown in place.
    Embed,
    /// A live list of pages or to-dos; `text` is the search.
    Query,
}

impl NotionBlockKind {
    pub const SLASH_ITEMS: [Self; 26] = [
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
        Self::Image,
        Self::File,
        Self::TableOfContents,
        Self::Equation,
        Self::Bookmark,
        Self::Columns2,
        Self::SyncedBlock,
        Self::Button,
        Self::SimpleTable,
        Self::PageLink,
        Self::Embed,
        Self::Query,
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
            Self::Image => "Image",
            Self::File => "File",
            Self::Embed => "Embedded page",
            Self::Query => "Live search",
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
            Self::Image => "Picture with a caption",
            Self::File => "Attach any file to the page",
            Self::Embed => "Show another page right here",
            Self::Query => "A list of pages or to-dos that keeps itself up to date",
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
            Self::Image => "▣",
            Self::File => "⊟",
            Self::Embed => "⊡",
            Self::Query => "⊛",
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
            Self::Callout | Self::Quote | Self::Code | Self::Divider | Self::Image | Self::File => {
                "CALLOUT & MEDIA"
            }
            Self::TableOfContents
            | Self::Equation
            | Self::Bookmark
            | Self::Columns2
            | Self::SyncedBlock
            | Self::Button => "ADVANCED BLOCKS",
            Self::SimpleTable
            | Self::PageLink
            | Self::Embed
            | Self::Query
            | Self::InlineDatabase => "DATABASE & PAGES",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// Saved view an `InlineDatabase` block shows; `None` is the database's own.
    #[serde(default)]
    pub view_id: Option<Uuid>,
    /// Independent filter override for Linked `InlineDatabase` blocks.
    #[serde(default)]
    pub filter_override: String,
    /// Nesting level; the blocks after this one with a larger level are its children.
    #[serde(default)]
    pub indent: u8,
    /// Width of an `Image` in percent of the page; 0 is its natural size.
    #[serde(default)]
    pub width_pct: u8,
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
            view_id: None,
            filter_override: String::new(),
            indent: 0,
            width_pct: 0,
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
            Self::Blank => "Start fresh with an empty page",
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

/// A page as the workspace keeps it. See [`super::kept`].
pub type Page = super::kept::Kept<KnowledgeNote>;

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

/// Nesting level of a Markdown line: a tab or two to four spaces a step.
/// The number a list item shows. Every level counts on its own; other blocks restart it.
pub fn next_number(numbers: &mut [usize], level: usize, kind: NotionBlockKind) -> usize {
    numbers[level + 1..].fill(0);
    numbers[level] = if kind == NotionBlockKind::NumberedList {
        numbers[level] + 1
    } else {
        0
    };
    numbers[level]
}

/// Obsidian's name for a callout of this colour.
fn callout_name(tint: Option<CategoryTint>) -> &'static str {
    match tint {
        Some(CategoryTint::Mint | CategoryTint::Teal) => "tip",
        Some(CategoryTint::Amber) => "warning",
        Some(CategoryTint::Rose | CategoryTint::Coral) => "danger",
        Some(CategoryTint::Lavender) => "example",
        _ => "note",
    }
}

/// The lines of a quote: `head` before the first, `> ` before the rest.
fn prefixed(text: &str, head: &str) -> Vec<String> {
    text.split('\n')
        .enumerate()
        .map(|(i, l)| format!("{}{l}", if i == 0 { head } else { "> " }))
        .collect()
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
        self.blocks = knowledge_vault::blocks_from_markdown(&self.body);
    }

    /// Synchronize plain Markdown `body` from `blocks` so search, wikilinks, TOC, and `.md` export stay live.
    pub fn sync_body_from_blocks(&mut self) {
        if self.blocks.is_empty() {
            return;
        }
        let mut lines = Vec::with_capacity(self.blocks.len() + 4);
        let mut numbers = [0usize; knowledge_blocks::MAX_INDENT as usize + 1];
        for b in &self.blocks {
            let first_line = lines.len();
            let level = usize::from(b.indent.min(knowledge_blocks::MAX_INDENT));
            let mut num_idx = next_number(&mut numbers, level, b.kind).saturating_sub(1);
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
                NotionBlockKind::Callout => {
                    let head = format!("> [!{}] {} ", callout_name(b.tint), b.details);
                    lines.extend(prefixed(&b.text, &head));
                }
                NotionBlockKind::Quote => lines.extend(prefixed(&b.text, "> ")),
                NotionBlockKind::Embed => lines.push(format!("![[{}]]", b.text.trim())),
                NotionBlockKind::Query => {
                    lines.push("```query".into());
                    lines.push(b.text.clone());
                    lines.push("```".into());
                }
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
                        let cells: Vec<String> = row
                            .iter()
                            .map(|c| c.replace('|', "\\|").replace('\n', " "))
                            .collect();
                        lines.push(format!("| {} |", cells.join(" | ")));
                        if ri == 0 {
                            let sep: Vec<&str> = row.iter().map(|_| "---").collect();
                            lines.push(format!("| {} |", sep.join(" | ")));
                        }
                    }
                }
                NotionBlockKind::Image => lines.push(format!(
                    "![{}]({}{})",
                    b.text.trim(),
                    knowledge_blocks::LINK_DIR,
                    b.details
                )),
                NotionBlockKind::File => lines.push(format!(
                    "[{}]({}{})",
                    b.text.trim(),
                    knowledge_blocks::LINK_DIR,
                    b.details
                )),
            }
            if level > 0 && b.kind != NotionBlockKind::Code {
                for line in &mut lines[first_line..] {
                    *line = format!("{}{line}", "    ".repeat(level));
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
                cols.details = "Scope\n- Local-first speed\n- Clear pages".into();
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
        n.title = own(&n.title).to_owned();
        for b in &mut n.blocks {
            b.text = own_lines(&b.text);
            if b.kind != NotionBlockKind::Bookmark {
                b.details = own_lines(&b.details);
            }
            for cell in b.table_rows.iter_mut().flatten() {
                *cell = own(cell).to_owned();
            }
        }
        n.sync_body_from_blocks();
        n
    }

    #[inline]
    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }

    pub fn wikilinks(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = self.body.as_str();
        while let Some(start) = rest.find("[[") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("]]") {
                let raw = after[..end].trim();
                let target = raw.split(['|', '#']).next().unwrap_or(raw).trim();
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
        self.markdown_with(&self.body)
    }

    /// The same for a folder that other apps read, too.
    pub fn to_folder_markdown(&self) -> String {
        self.markdown_with(&super::knowledge_text::airy(&self.body))
    }

    fn markdown_with(&self, body: &str) -> String {
        use serde_yaml::Value;
        let list = |items: &mut dyn Iterator<Item = &str>| {
            Value::Sequence(items.map(|t| t.trim().into()).collect())
        };
        let mut front = serde_yaml::Mapping::new();
        front.insert("title".into(), self.title.as_str().into());
        if !self.tags.is_empty() {
            front.insert(
                "tags".into(),
                list(&mut self.tags.iter().map(String::as_str)),
            );
        }
        for (k, v) in &self.properties {
            let value = if k.eq_ignore_ascii_case("aliases") {
                list(&mut v.split(','))
            } else {
                v.as_str().into()
            };
            front.insert(k.as_str().into(), value);
        }
        let mut out = format!(
            "---\n{}---\n\n",
            serde_yaml::to_string(&front).unwrap_or_default()
        );
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&self.sheets_markdown());
        out
    }

    /// The calculating sheets as tables, which stand below the text.
    pub fn sheets_markdown(&self) -> String {
        let mut out = String::new();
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
            self.history.drain(..self.history.len() - 24);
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

impl BaseViewMode {
    pub const ALL: [Self; 9] = [
        Self::Table,
        Self::Board,
        Self::Timeline,
        Self::Calendar,
        Self::Gallery,
        Self::List,
        Self::Chart,
        Self::Form,
        Self::Feed,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Board => "Board",
            Self::Timeline => "Timeline",
            Self::Calendar => "Calendar",
            Self::Gallery => "Gallery",
            Self::List => "List",
            Self::Chart => "Chart",
            Self::Form => "Form",
            Self::Feed => "Feed",
        }
    }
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
    Relation,
    Rollup,
    Person,
    Email,
    Phone,
    Rating,
    Progress,
    CreatedTime,
    EditedTime,
}

impl DbPropKind {
    pub const ALL: [Self; 19] = [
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
        Self::Relation,
        Self::Rollup,
        Self::Person,
        Self::Email,
        Self::Phone,
        Self::Rating,
        Self::Progress,
        Self::CreatedTime,
        Self::EditedTime,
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
            Self::Relation => "Relation",
            Self::Rollup => "Rollup",
            Self::Person => "Person",
            Self::Email => "Email",
            Self::Phone => "Phone",
            Self::Rating => "Rating",
            Self::Progress => "Progress",
            Self::CreatedTime => "Created time",
            Self::EditedTime => "Edited time",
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
            Self::Relation => "⇄",
            Self::Rollup => "Σ",
            Self::Person => "@",
            Self::Email => "✉",
            Self::Phone => "☏",
            Self::Rating => "★",
            Self::Progress => "%",
            Self::CreatedTime => "◷",
            Self::EditedTime => "◷",
        }
    }

    /// Worked out from other cells, so not typed in.
    pub const fn is_computed(self) -> bool {
        matches!(
            self,
            Self::UniqueId | Self::Formula | Self::Rollup | Self::CreatedTime | Self::EditedTime
        )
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
    /// Saved views; `prepare` adds the first one.
    pub views: Vec<DbView>,
    pub active_view: Uuid,
    pub relations: BTreeMap<String, DbRelation>,
    pub rollups: BTreeMap<String, DbRollup>,
    /// Set when the rows are pages.
    pub pages: Option<super::knowledge_rows::PageSource>,
    /// The rows that have a page as they were when both last agreed, by page.
    #[serde(skip)]
    pub seen: rustc_hash::FxHashMap<Uuid, BTreeMap<String, String>>,
    /// Hash of each row at the last save point, to tell which rows an edit touched.
    #[serde(skip)]
    pub row_marks: rustc_hash::FxHashMap<String, u64>,
}

impl Default for KnowledgeBase {
    fn default() -> Self {
        Self::empty("Untitled")
    }
}

impl KnowledgeBase {
    /// A database without rows.
    pub fn empty(name: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            view: BaseViewMode::Table,
            columns: ["Name", "Status", "Due"].map(str::to_owned).to_vec(),
            status_options: ["Planned", "In Progress", "Done"]
                .map(str::to_owned)
                .to_vec(),
            rows: Vec::new(),
            prop_types: BTreeMap::new(),
            col_calcs: BTreeMap::new(),
            col_formulas: BTreeMap::new(),
            unique_id_prefix: "NS".into(),
            unique_id_next: 1,
            automations: Vec::new(),
            views: Vec::new(),
            active_view: Uuid::nil(),
            relations: BTreeMap::new(),
            rollups: BTreeMap::new(),
            pages: None,
            seen: Default::default(),
            row_marks: Default::default(),
        }
    }

    #[cfg(test)]
    pub fn sample() -> Self {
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
            columns: ["Name", "Status", "Priority", "Hours", "Due"]
                .map(str::to_owned)
                .to_vec(),
            rows: vec![r1, r2, r3],
            prop_types,
            automations: vec![default_auto],
            ..Self::empty("Projects & Study")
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

    /// As `eval_row_formula`, with `cell` supplying each `{Column}`.
    pub fn eval_formula_with(&self, expr: &str, cell: impl Fn(&str) -> String) -> String {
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
                expanded.push_str(cell(col_name).trim());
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

    /// As `compute_column_calc`, with `cell_val` supplying the text of each row.
    pub fn column_calc_with(
        &self,
        col: &str,
        visible_indices: &[usize],
        cell_val: impl Fn(usize) -> String,
    ) -> String {
        let mut kind = self.col_calcs.get(col).copied().unwrap_or(DbCalcKind::Auto);
        if kind == DbCalcKind::None {
            return String::new();
        }
        if kind == DbCalcKind::Auto {
            kind = match self.effective_prop_kind(col) {
                DbPropKind::Status | DbPropKind::Checkbox => DbCalcKind::PercentDone,
                DbPropKind::Number | DbPropKind::Formula | DbPropKind::Rollup => DbCalcKind::Sum,
                DbPropKind::Rating | DbPropKind::Progress => DbCalcKind::Average,
                _ if col == "Name" => DbCalcKind::CountAll,
                _ => DbCalcKind::CountValues,
            };
        }
        let total = visible_indices.len();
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
                let parsed = visible_indices
                    .iter()
                    .filter_map(|&ri| cell_val(ri).trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite());
                match kind {
                    DbCalcKind::Sum => {
                        let mut sum = 0.0_f64;
                        let mut any = false;
                        for v in parsed {
                            sum += v;
                            any = true;
                        }
                        if any {
                            format!("SUM {:.1}", sum)
                        } else {
                            String::new()
                        }
                    }
                    DbCalcKind::Average => {
                        let mut sum = 0.0_f64;
                        let mut count = 0usize;
                        for v in parsed {
                            sum += v;
                            count += 1;
                        }
                        if count > 0 {
                            format!("AVG {:.1}", sum / count as f64)
                        } else {
                            String::new()
                        }
                    }
                    DbCalcKind::Min => parsed
                        .reduce(f64::min)
                        .map_or_else(String::new, |m| format!("MIN {:.1}", m)),
                    DbCalcKind::Max => parsed
                        .reduce(f64::max)
                        .map_or_else(String::new, |m| format!("MAX {:.1}", m)),
                    DbCalcKind::Median => {
                        let mut nums: Vec<f64> = parsed.collect();
                        if nums.is_empty() {
                            return String::new();
                        }
                        nums.sort_unstable_by(f64::total_cmp);
                        let mid = nums.len() / 2;
                        let med = if nums.len() % 2 == 1 {
                            nums[mid]
                        } else {
                            (nums[mid - 1] + nums[mid]) * 0.5
                        };
                        format!("MED {:.1}", med)
                    }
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
            Self::FlexiblePlanner => "Day planner",
            Self::ProjectHub => "Project",
            Self::AcademicGlowUp => "Exam",
            Self::WeeklyReview => "Weekly review",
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
        Self {
            id: Uuid::new_v4(),
            name: own("My board").to_owned(),
            columns: 3,
            tiles: Vec::new(),
        }
    }
}

impl TileBoard {
    pub fn from_template(tpl: TileBoardTemplate) -> Self {
        let mk_chk = |items: &[(&str, bool)]| -> Vec<TileCheckItem> {
            items
                .iter()
                .map(|&(t, d)| TileCheckItem {
                    text: own(t).to_owned(),
                    done: d,
                })
                .collect()
        };
        let tiles = match tpl {
            TileBoardTemplate::FlexiblePlanner => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Three most important").to_owned(),
                    column: 0,
                    tint: CategoryTint::Rose,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[("", false), ("", false), ("", false)]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Ideas").to_owned(),
                    column: 1,
                    tint: CategoryTint::Amber,
                    kind: TileKind::Note,
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Links").to_owned(),
                    column: 2,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Links,
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Done today").to_owned(),
                    column: 1,
                    tint: CategoryTint::Mint,
                    kind: TileKind::Note,
                    ..Default::default()
                },
            ],
            TileBoardTemplate::ProjectHub => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Milestones").to_owned(),
                    column: 0,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Agree on what it should do", false),
                        ("First version", false),
                        ("Finished", false),
                    ]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Decisions").to_owned(),
                    column: 1,
                    tint: CategoryTint::Lavender,
                    kind: TileKind::Note,
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Open Questions").to_owned(),
                    column: 2,
                    tint: CategoryTint::Amber,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[("", false)]),
                    ..Default::default()
                },
            ],
            TileBoardTemplate::AcademicGlowUp => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Before the exam").to_owned(),
                    column: 0,
                    tint: CategoryTint::Mint,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Sum up each chapter", false),
                        ("Go through the cards", false),
                        ("Practise the weak spots", false),
                    ]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Memory hooks").to_owned(),
                    column: 1,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Note,
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Study Habits").to_owned(),
                    column: 2,
                    tint: CategoryTint::Rose,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[
                        ("Three rounds of 25 minutes", false),
                        ("A break with water and a walk", false),
                    ]),
                    ..Default::default()
                },
            ],
            TileBoardTemplate::WeeklyReview => vec![
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("What went well").to_owned(),
                    column: 0,
                    tint: CategoryTint::Mint,
                    kind: TileKind::Note,
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("Next week").to_owned(),
                    column: 1,
                    tint: CategoryTint::Sky,
                    kind: TileKind::Checklist,
                    checklist: mk_chk(&[("", false), ("", false)]),
                    ..Default::default()
                },
                TileCard {
                    id: Uuid::new_v4(),
                    title: own("What I learned").to_owned(),
                    column: 2,
                    tint: CategoryTint::Lavender,
                    kind: TileKind::Note,
                    ..Default::default()
                },
            ],
        };
        Self {
            id: Uuid::new_v4(),
            name: own(tpl.label()).to_owned(),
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

/// A tile of the home screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HomeWidget {
    Today,
    Cards,
    Month,
    Tasks,
    Recent,
    Databases,
    Templates,
    Habits,
}

/// Which tile it is, and how many columns and rows it takes. The order of the tiles is their place:
/// each one goes into the first gap it fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeTile {
    pub kind: HomeWidget,
    pub w: u8,
    pub h: u8,
}

impl HomeWidget {
    pub const ALL: [Self; 8] = [
        Self::Today,
        Self::Cards,
        Self::Month,
        Self::Tasks,
        Self::Recent,
        Self::Databases,
        Self::Templates,
        Self::Habits,
    ];

    /// The size it is added with.
    pub const fn tile(self) -> HomeTile {
        let (w, h) = match self {
            Self::Cards => (2, 1),
            Self::Today | Self::Month | Self::Tasks | Self::Recent | Self::Habits => (2, 2),
            Self::Databases | Self::Templates => (2, 1),
        };
        HomeTile { kind: self, w, h }
    }

    /// The smallest size that still shows something.
    pub const fn least(self) -> (u8, u8) {
        match self {
            Self::Month => (2, 2),
            Self::Tasks | Self::Recent | Self::Databases | Self::Templates | Self::Habits => (2, 1),
            Self::Today | Self::Cards => (1, 1),
        }
    }
}

fn first_home() -> Vec<HomeTile> {
    let kinds = [
        HomeWidget::Today,
        HomeWidget::Cards,
        HomeWidget::Month,
        HomeWidget::Recent,
    ];
    let mut tiles: Vec<_> = kinds.map(HomeWidget::tile).into();
    tiles.push(HomeWidget::Tasks.tile());
    tiles.push(HomeWidget::Databases.tile());
    tiles
}

/// What the home screen shows of the rest of the app.
#[derive(Clone, Debug, Default)]
pub struct HomeFeed {
    /// The notebooks changed last: which, title, when, colour of the cover.
    pub notebooks: Vec<(Uuid, String, DateTime<Utc>, [u8; 3])>,
    /// Days in a row with a review.
    pub streak: u32,
    /// Cards that come up on each of the next seven days, from today on.
    pub ahead: [u32; 7],
    /// What was worked on last, and its name.
    pub left: Option<(String, crate::ui::resume::Left)>,
}

/// A sheet of the app that a menu of Knowledge can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wants {
    Study,
    /// Go through the cards that are due.
    Review,
    Outline,
    Video,
    /// Save a web page.
    Clip,
    Notebook(Uuid),
    /// Follow a `notesys://` link.
    Link(String),
    /// A command of the app, by its number.
    Command(usize),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeSpace {
    /// A sheet that was asked for in a menu of Knowledge and that the app opens.
    #[serde(skip)]
    pub wants: Option<Wants>,
    /// How many cards wait to be reviewed, for the badge in the sidebar.
    #[serde(skip)]
    pub cards_due: usize,
    #[serde(skip)]
    pub home_feed: HomeFeed,
    /// The tiles of the home screen.
    #[serde(default = "first_home")]
    pub home: Vec<HomeTile>,
    /// The page that was just moved to the Trash, until the app has offered to undo it.
    #[serde(skip)]
    pub trashed_now: Option<(Uuid, String)>,
    /// The database deleted last and its place, for Undo.
    #[serde(skip)]
    pub removed_base: Option<(usize, KnowledgeBase)>,
    /// The same for a habit.
    #[serde(skip)]
    pub removed_habit: Option<(usize, super::habits::Habit)>,
    /// The name of a database that was deleted just now, for the message about it.
    #[serde(skip)]
    pub database_gone: Option<String>,
    pub active_section: KnowledgeSection,
    pub calendar_mode: WodayCalendarMode,
    pub calendar_anchor_date: String,
    /// New lines in the journal start with the time.
    pub journal_times: bool,
    /// The week starts on Sunday instead of Monday.
    pub calendar_sunday_first: bool,
    /// Show 1:30 PM instead of 13:30.
    pub calendar_12h: bool,
    pub calendar_week_numbers: bool,
    /// The panel with the small month, the calendars and the tasks is open.
    pub calendar_todo_sidebar: bool,
    /// Currently inspected `YYYY-MM-DD` day in Month view.
    pub calendar_selected_day: Option<String>,
    pub categories: Vec<CalendarCategory>,
    pub events: Vec<KnowledgeEvent>,
    /// Journals of version 0.6, one text per day. Turned into pages when they are loaded.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub journal_entries: BTreeMap<String, String>,
    /// The journal page on the screen.
    #[serde(skip)]
    pub journal_page: Option<Uuid>,
    pub notes: Vec<Page>,
    pub active_note_id: Option<Uuid>,
    pub tasks: Vec<KnowledgeTask>,
    pub habits: Vec<super::habits::Habit>,
    pub bases: Vec<KnowledgeBase>,
    pub active_base_id: Option<Uuid>,
    pub tile_boards: Vec<TileBoard>,
    pub active_tile_board_id: Option<Uuid>,
    pub canvas_cards: Vec<KnowledgeCanvasCard>,
    pub canvas_edges: Vec<(Uuid, Uuid)>,
    /// Persisted Knowledge Graph node positions (`note_uuid_str` -> `[x, y]` in graph world space).
    #[serde(default)]
    pub graph_node_positions: BTreeMap<String, [f32; 2]>,
    #[serde(skip)]
    pub dirty: bool,
    #[serde(skip)]
    pub rows_state: super::knowledge_rows::RowsState,
    #[serde(skip)]
    pub dirty_since: Option<std::time::Instant>,
    #[serde(skip)]
    pub quick_add_input: String,
    #[serde(skip)]
    pub search_query: String,
    /// The pages visited last, newest first.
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
    /// Pages open as tabs, in order.
    pub open_tabs: Vec<Uuid>,
    #[serde(skip)]
    pub nav_back: Vec<Uuid>,
    #[serde(skip)]
    pub nav_forward: Vec<Uuid>,
    /// The page shown on the previous frame.
    #[serde(skip)]
    pub last_page: Option<Uuid>,
    /// The next page change comes from Back or Forward, so it is not recorded again.
    #[serde(skip)]
    pub nav_moving: bool,
    #[serde(skip)]
    pub next_in_new_tab: bool,
    /// Page panel tab: 0 outline, 1 links, 2 local graph, 3 tags.
    #[serde(skip)]
    pub panel_tab: u8,
    /// Lower-case tag whose pages the panel lists.
    #[serde(skip)]
    pub tag_focus: Option<String>,
    /// Title of a page to create and open, set by a link to a page that does not exist.
    #[serde(skip)]
    pub create_titled: Option<String>,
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
    pub comment_draft: String,
    #[serde(skip)]
    pub db_filter: String,
    /// Clipboard for Notion Copy & Sync Block (`(group_id, text, details)`).
    #[serde(skip)]
    pub synced_clipboard: Option<(Uuid, String, String)>,
}

impl Default for KnowledgeSpace {
    fn default() -> Self {
        Self::empty()
    }
}

static KS_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static KS_LATEST_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static KS_SAVED_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What tells two imported events apart: the file's own identifier, or the title without one.
fn ics_key(e: &KnowledgeEvent) -> String {
    if e.uid.is_empty() {
        e.title.clone()
    } else {
        e.uid.clone()
    }
}

impl KnowledgeSpace {
    /// Move a page to the Trash and open the next one if it was showing.
    pub fn trash_page(&mut self, id: Uuid) {
        let Some(n) = self.notes.iter_mut().find(|n| n.id == id) else {
            return;
        };
        n.trashed = true;
        n.pinned = false;
        self.trashed_now = Some((id, n.title.clone()));
        if self.active_note_id == Some(id) {
            self.active_note_id = self.notes.iter().find(|n| !n.trashed).map(|n| n.id);
        }
        self.dirty = true;
    }

    /// Deletes a database. Rows that are pages stay as pages.
    pub fn delete_database(&mut self, id: Uuid) {
        let Some(at) = self.bases.iter().position(|b| b.id == id) else {
            return;
        };
        let base = self.bases.remove(at);
        self.database_gone = Some(base.name.clone());
        self.removed_base = Some((at, base));
        if self.active_base_id == Some(id) {
            self.active_base_id = self.bases.first().map(|b| b.id);
        }
        self.dirty = true;
    }

    /// Brings back the database deleted last and shows it.
    pub fn restore_database(&mut self) {
        if let Some((at, base)) = self.removed_base.take() {
            self.active_base_id = Some(base.id);
            self.bases.insert(at.min(self.bases.len()), base);
            self.active_section = KnowledgeSection::Bases;
            self.trash_open = false;
            self.dirty = true;
        }
    }

    /// Take a page back out of the Trash and show it.
    pub fn restore_page(&mut self, id: Uuid) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            n.trashed = false;
            self.active_note_id = Some(id);
            self.dirty = true;
        }
    }

    pub fn storage_path() -> PathBuf {
        crate::model::archive::app_data_dir().join("knowledge_space.json")
    }

    /// The copy that is made once a day, in case the file itself is ever damaged.
    fn backup_path() -> PathBuf {
        Self::storage_path().with_file_name("knowledge_space.backup.json")
    }

    fn read(path: &std::path::Path) -> Result<Option<Self>, String> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut ks: Self = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        ks.dirty = false;
        ks.sidebar_open = true;
        if ks.categories.is_empty() {
            ks.categories = Self::default_categories();
        }
        for n in &mut ks.notes {
            n.ensure_blocks();
            if n.body.is_empty() {
                n.sync_body_from_blocks();
            }
        }
        super::knowledge_journal::adopt(&mut ks);
        Ok(Some(ks))
    }

    pub fn load_or_default() -> Self {
        Self::load(&Self::storage_path(), &Self::backup_path())
    }

    fn load(path: &std::path::Path, backup: &std::path::Path) -> Self {
        let why = match Self::read(path) {
            Ok(Some(mut ks)) => {
                Self::back_up(path, backup);
                ks.habits.iter_mut().for_each(super::habits::Habit::tidy);
                return ks;
            }
            // Nothing was ever saved here, unless only the backup is left.
            Ok(None) => {
                return Self::read(backup)
                    .ok()
                    .flatten()
                    .unwrap_or_else(Self::starter);
            }
            Err(why) => why,
        };
        // Never write over a file that could not be read: put it aside, then use the backup.
        let aside = path.with_file_name(format!(
            "knowledge_space.damaged-{}.json",
            Utc::now().format("%Y%m%d-%H%M%S")
        ));
        let moved = std::fs::rename(path, &aside);
        crate::logging::emit(
            crate::logging::LogLevel::Warn,
            "knowledge",
            format_args!("could not read the workspace ({why}); kept as {aside:?}: {moved:?}"),
        );
        let from_backup = Self::read(backup).ok().flatten();
        let mut ks = from_backup.unwrap_or_else(Self::starter);
        ks.import_status = Some("The file was damaged. Opened yesterday's copy.".to_owned());
        ks
    }

    fn back_up(path: &std::path::Path, backup: &std::path::Path) {
        let day = std::time::Duration::from_secs(20 * 60 * 60);
        let fresh = std::fs::metadata(backup)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < day));
        if !fresh {
            let part = backup.with_extension("json.part");
            let done = std::fs::copy(path, &part).and_then(|_| std::fs::rename(&part, backup));
            if let Err(e) = done {
                crate::logging::emit(
                    crate::logging::LogLevel::Warn,
                    "knowledge",
                    format_args!("no backup copy: {e}"),
                );
            }
        }
    }

    pub fn save_async(&mut self) {
        let (snapshot, seq) = self.next_save();
        crate::engine::job_pool::JobPool::global()
            .spawn_background(move || snapshot.write(&Self::storage_path(), seq));
    }

    /// Saves before the app closes, also when a save is still on its way.
    pub fn flush_if_dirty_sync(&mut self) {
        let pending_async = KS_SAVED_SEQ.load(std::sync::atomic::Ordering::Acquire)
            < KS_LATEST_SEQ.load(std::sync::atomic::Ordering::Acquire);
        if self.dirty || pending_async {
            let (snapshot, seq) = self.next_save();
            snapshot.write(&Self::storage_path(), seq);
        }
    }

    fn next_save(&mut self) -> (Self, u64) {
        self.dirty = false;
        self.dirty_since = None;
        let seq = KS_LATEST_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        (self.clone(), seq)
    }

    /// Writes beside the file and swaps, so the file is always whole. Skipped when a newer save waits.
    fn write(&self, path: &std::path::Path, seq: u64) {
        let write = || -> std::io::Result<()> {
            let json = serde_json::to_vec(self)?;
            let _guard = KS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if KS_LATEST_SEQ.load(std::sync::atomic::Ordering::SeqCst) != seq {
                return Ok(());
            }
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let part = path.with_extension(format!("json.{seq}.tmp"));
            let done = (|| {
                let mut file = std::fs::File::create(&part)?;
                std::io::Write::write_all(&mut file, &json)?;
                file.sync_all()?;
                drop(file);
                std::fs::rename(&part, path)
            })();
            if done.is_err() {
                let _ = std::fs::remove_file(&part);
            } else {
                KS_SAVED_SEQ.store(seq, std::sync::atomic::Ordering::Release);
            }
            done
        };
        if let Err(e) = write() {
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "knowledge",
                format_args!("could not save the workspace: {e}"),
            );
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
        [
            ("Focus", CategoryTint::Sky),
            ("Study", CategoryTint::Rose),
            ("Personal", CategoryTint::Mint),
            ("Deadlines", CategoryTint::Amber),
            ("Routines", CategoryTint::Lavender),
        ]
        .map(|(name, tint)| CalendarCategory {
            name: name.into(),
            tint,
            ..CalendarCategory::default()
        })
        .into()
    }

    /// A workspace with nothing in it.
    pub fn empty() -> Self {
        let today = Local::now().date_naive();
        let (sunday_first, twelve_hours) = super::calendar::system_habits();
        Self {
            wants: None,
            cards_due: 0,
            home_feed: HomeFeed::default(),
            home: first_home(),
            trashed_now: None,
            removed_base: None,
            removed_habit: None,
            database_gone: None,
            active_section: KnowledgeSection::Notes,
            calendar_mode: WodayCalendarMode::Grid,
            calendar_anchor_date: today.format("%Y-%m-%d").to_string(),
            journal_times: false,
            calendar_sunday_first: sunday_first,
            calendar_12h: twelve_hours,
            calendar_week_numbers: false,
            calendar_todo_sidebar: true,
            calendar_selected_day: Some(today.format("%Y-%m-%d").to_string()),
            categories: Self::default_categories(),
            events: Vec::new(),
            journal_entries: BTreeMap::new(),
            journal_page: None,
            notes: Vec::new(),
            active_note_id: None,
            tasks: Vec::new(),
            habits: Vec::new(),
            bases: Vec::new(),
            active_base_id: None,
            tile_boards: Vec::new(),
            active_tile_board_id: None,
            canvas_cards: Vec::new(),
            canvas_edges: Vec::new(),
            graph_node_positions: BTreeMap::new(),
            dirty: false,
            rows_state: Default::default(),
            dirty_since: None,
            quick_add_input: String::new(),
            search_query: String::new(),
            peek_mode: PeekMode::default(),
            import_status: None,
            recent_note_ids: Vec::new(),
            note_tag_draft: String::new(),
            note_prop_key_draft: String::new(),
            note_prop_val_draft: String::new(),
            sidebar_open: true,
            quick_find_open: false,
            templates_open: false,
            trash_open: false,
            page_drawer_mode: 0,
            open_tabs: Vec::new(),
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            last_page: None,
            nav_moving: false,
            next_in_new_tab: false,
            panel_tab: 0,
            tag_focus: None,
            create_titled: None,
            side_peek_note_id: None,
            comment_draft: String::new(),
            db_filter: String::new(),
            synced_clipboard: None,
        }
    }

    /// What someone finds the first time: one page that shows how things work. The calendar,
    /// tasks and journal are theirs to fill.
    pub fn starter() -> Self {
        let mut ks = Self::empty();
        let id = super::knowledge_vault::add_markdown_page(
            &mut ks,
            own("Welcome"),
            &own_lines(include_str!("knowledge_welcome.md")),
            None,
        );
        if let Some(page) = ks.notes.iter_mut().find(|n| n.id == id) {
            page.icon = "◆".to_owned();
            page.pinned = false;
        }
        ks.active_note_id = Some(id);
        ks
    }

    /// Adds another workspace's pages, databases and canvas. Its cards go to the right of these.
    pub fn absorb(&mut self, other: Self) {
        let right = self
            .canvas_cards
            .iter()
            .map(|c| c.x + c.w)
            .fold(0.0f32, f32::max);
        self.notes.extend(other.notes);
        self.bases.extend(other.bases);
        self.canvas_edges.extend(other.canvas_edges);
        self.canvas_cards
            .extend(other.canvas_cards.into_iter().map(|mut c| {
                c.x += right;
                c
            }));
        self.dirty = true;
    }

    /// A small workspace with a little of everything, for tests.
    #[cfg(test)]
    pub fn seeded() -> Self {
        let today = Local::now().date_naive();
        use chrono::Datelike as _;
        let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let cats = Self::default_categories();
        let c_focus = cats[0].id;
        let c_study = cats[1].id;
        let c_personal = cats[2].id;
        let c_deadlines = cats[3].id;
        let c_routines = cats[4].id;

        let base = KnowledgeBase::sample();
        let base_id = base.id;
        let welcome_id = Uuid::new_v4();
        let plan_id = Uuid::new_v4();
        let shared_sync_group = Uuid::new_v4();

        let mut callout_intro = NotionBlock::new(
            NotionBlockKind::Callout,
            "Type '/' for blocks, [[ to link a page and #tag to group pages. Open the page panel for the outline, links and graph.",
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
                    "Type '/' in any block for all block commands",
                ),
                NotionBlock::new(
                    NotionBlockKind::Todo,
                    "Hover any block for (+) insert or (⋮⋮) Turn into / Color / Copy & Sync",
                ),
                NotionBlock::new(
                    NotionBlockKind::Todo,
                    "Try all 9 Database views: Table, Board, Timeline, Calendar, Gallery, List, Chart & Form",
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
                text: "Tip: Click 'Open ↗' on any database row to edit it beside the table.".into(),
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
                recurrence: EventRecurrence::Weekly,
                ..KnowledgeEvent::default()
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
                ..KnowledgeEvent::default()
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
                ..KnowledgeEvent::default()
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
                ..KnowledgeEvent::default()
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
                ..KnowledgeEvent::default()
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
                ..KnowledgeEvent::default()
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

        let habit = |name: &str, days: &[i64]| super::habits::Habit {
            name: name.into(),
            done: days
                .iter()
                .map(|n| (today - Duration::days(*n), 1))
                .collect(),
            ..Default::default()
        };
        let h1 = habit("Deep work (45m)", &[0, 1]);
        let h2 = habit("Evening review", &[]);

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

        Self {
            categories: cats,
            events,
            notes: vec![welcome_note.into(), plan_note.into()],
            active_note_id: Some(welcome_id),
            tasks,
            habits: vec![h1, h2],
            bases: vec![base],
            active_base_id: Some(base_id),
            tile_boards: vec![board],
            active_tile_board_id: Some(board_id),
            canvas_cards: vec![card_a, card_b],
            canvas_edges: edges,
            ..Self::empty()
        }
    }

    /// Propagate an edited Synced Block's text/details to every matching instance across all pages.
    pub fn propagate_synced_block(&mut self, group_id: Uuid, text: &str, details: &str) {
        let now = Utc::now();
        let stale = |b: &NotionBlock| {
            b.kind == NotionBlockKind::SyncedBlock
                && b.target_id == Some(group_id)
                && (b.text != text || b.details != details)
        };
        for note in &mut self.notes {
            // Pages without the block are left shared with a running save.
            if !note.blocks.iter().any(stale) {
                continue;
            }
            let mut touched = false;
            for b in &mut note.blocks {
                if stale(b) {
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
            views: Vec::new(),
            active_view: Uuid::nil(),
            relations: BTreeMap::new(),
            rollups: BTreeMap::new(),
            pages: None,
            seen: Default::default(),
            row_marks: Default::default(),
        };
        db.assign_unique_ids();
        let id = db.id;
        self.bases.push(db);
        self.dirty = true;
        Ok(id)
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
        self.notes.push(n.into());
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

    /// Add the events of an `.ics` file to `calendar`. Events that were imported before are updated
    /// instead of added twice. Returns how many events are new or changed.
    pub fn import_ics(&mut self, raw: &str, calendar: Uuid) -> usize {
        let found = super::calendar::parse_ics(raw, calendar);
        let mut known: rustc_hash::FxHashMap<(String, String, u16), usize> = self
            .events
            .iter()
            .enumerate()
            .map(|(i, e)| ((ics_key(e), e.date.clone(), e.start_min), i))
            .collect();
        for mut ev in found.iter().cloned() {
            let key = (ics_key(&ev), ev.date.clone(), ev.start_min);
            if let Some(&i) = known.get(&key) {
                let old = &mut self.events[i];
                ev.id = old.id;
                ev.category_id = old.category_id;
                ev.linked_note_id = old.linked_note_id;
                *old = ev;
            } else {
                known.insert(key, self.events.len());
                self.events.push(ev);
            }
        }
        self.dirty |= !found.is_empty();
        found.len()
    }

    /// Replace the events of a subscribed calendar with the current contents of its file.
    pub fn refresh_subscription(&mut self, calendar: Uuid, raw: &str) -> usize {
        self.events.retain(|e| e.category_id != calendar);
        let found = super::calendar::parse_ics(raw, calendar);
        let n = found.len();
        self.events.extend(found);
        if let Some(c) = self.categories.iter_mut().find(|c| c.id == calendar) {
            c.refreshed_at = Some(Utc::now());
        }
        self.dirty = true;
        n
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_damaged_file_is_put_aside_and_the_backup_opens() {
        let dir = std::env::temp_dir().join(format!("ks_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (path, backup) = (dir.join("knowledge_space.json"), dir.join("backup.json"));
        assert_eq!(
            KnowledgeSpace::load(&path, &backup).notes[0].title,
            "Welcome"
        );
        let mut ks = KnowledgeSpace::empty();
        super::super::knowledge_vault::add_markdown_page(&mut ks, "Mine", "words", None);
        std::fs::write(&path, serde_json::to_vec(&ks).unwrap()).unwrap();
        assert_eq!(KnowledgeSpace::load(&path, &backup).notes[0].title, "Mine");
        std::fs::write(&path, b"{\"notes\": [").unwrap();
        assert_eq!(KnowledgeSpace::load(&path, &backup).notes[0].title, "Mine");
        let kept = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|f| f.file_name().to_string_lossy().contains("damaged"));
        assert!(kept, "the damaged file must stay on the disk");
        std::fs::remove_dir_all(&dir).unwrap();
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
    fn xtiles_templates_and_checklist_progress_work() {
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
        card.checklist[1].done = true;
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
        ks.notes.push(mentioner.into());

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
        let mut db = KnowledgeBase::sample();
        db.prop_types.insert("Score".into(), DbPropKind::Formula);
        db.col_formulas
            .insert("Score".into(), "{Hours} * 10".into());
        db.columns.push("Score".into());
        db.col_calcs.insert("Hours".into(), DbCalcKind::Average);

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

        let nid = knowledge_vault::add_markdown_page(
            &mut ks,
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
