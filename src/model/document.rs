use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ink::{
    Aabb, PageHyperlink, PageImage, PdfTextOverride, RecognizedInkSpan, RgbaColor, StickyNote,
    Stroke, TapeStrip, TextBox, TextMarkup, VectorShape,
};

/// Three first-class document types supported by NoteTypeSys.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DocumentKind {
    #[default]
    Notebook,
    Whiteboard,
    TextDocument,
}

impl DocumentKind {
    pub fn label(self) -> &'static str {
        match self {
            DocumentKind::Notebook => "Notebook",
            DocumentKind::Whiteboard => "Whiteboard",
            DocumentKind::TextDocument => "Text Document",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PaperSize {
    GoodNotesStandard,
    A3,
    #[default]
    A4,
    A5,
    A6,
    A7,
    UsLetter,
    Tabloid,
    Custom,
    // Added later: old archives never contain these names, and every one is a plain size.
    A2,
    A8,
    B4,
    B5,
    B6,
    UsLegal,
    HalfLetter,
    JuniorLegal,
    Executive,
    IndexCard,
    Slide16x9,
    Slide4x3,
    Square,
    PhoneTall,
}

impl PaperSize {
    pub fn dimensions_mm(self) -> (f32, f32) {
        match self {
            PaperSize::GoodNotesStandard => (166.0, 215.0),
            PaperSize::A3 => (297.0, 420.0),
            PaperSize::A4 => (210.0, 297.0),
            PaperSize::A5 => (148.0, 210.0),
            PaperSize::A6 => (105.0, 148.0),
            PaperSize::A7 => (74.0, 105.0),
            PaperSize::UsLetter => (215.9, 279.4),
            PaperSize::Tabloid => (279.4, 431.8),
            PaperSize::Custom => (210.0, 297.0),
            PaperSize::A2 => (420.0, 594.0),
            PaperSize::A8 => (52.0, 74.0),
            PaperSize::B4 => (250.0, 353.0),
            PaperSize::B5 => (176.0, 250.0),
            PaperSize::B6 => (125.0, 176.0),
            PaperSize::UsLegal => (215.9, 355.6),
            PaperSize::HalfLetter => (139.7, 215.9),
            PaperSize::JuniorLegal => (127.0, 203.2),
            PaperSize::Executive => (184.2, 266.7),
            PaperSize::IndexCard => (76.2, 127.0),
            PaperSize::Slide16x9 => (254.0, 143.0),
            PaperSize::Slide4x3 => (254.0, 190.5),
            PaperSize::Square => (210.0, 210.0),
            PaperSize::PhoneTall => (90.0, 160.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PaperSize::GoodNotesStandard => "Standard",
            PaperSize::A3 => "A3 (297 x 420 mm)",
            PaperSize::A4 => "A4 (210 x 297 mm)",
            PaperSize::A5 => "A5 (148 x 210 mm)",
            PaperSize::A6 => "A6 (105 x 148 mm)",
            PaperSize::A7 => "A7 (74 x 105 mm)",
            PaperSize::UsLetter => "Letter (8.5 x 11 in)",
            PaperSize::Tabloid => "Tabloid (11 x 17 in)",
            PaperSize::Custom => "Custom",
            PaperSize::A2 => "A2 (420 x 594 mm)",
            PaperSize::A8 => "A8 (52 x 74 mm)",
            PaperSize::B4 => "B4 (250 x 353 mm)",
            PaperSize::B5 => "B5 (176 x 250 mm)",
            PaperSize::B6 => "B6 (125 x 176 mm)",
            PaperSize::UsLegal => "Legal (8.5 x 14 in)",
            PaperSize::HalfLetter => "Half Letter (5.5 x 8.5 in)",
            PaperSize::JuniorLegal => "Junior Legal (5 x 8 in)",
            PaperSize::Executive => "Executive (7.25 x 10.5 in)",
            PaperSize::IndexCard => "Index Card (3 x 5 in)",
            PaperSize::Slide16x9 => "Slide 16:9",
            PaperSize::Slide4x3 => "Slide 4:3",
            PaperSize::Square => "Square (210 x 210 mm)",
            PaperSize::PhoneTall => "Phone / Tall 9:16",
        }
    }

    pub const ALL: [PaperSize; 22] = [
        PaperSize::GoodNotesStandard,
        PaperSize::A2,
        PaperSize::A3,
        PaperSize::A4,
        PaperSize::A5,
        PaperSize::A6,
        PaperSize::A7,
        PaperSize::A8,
        PaperSize::B4,
        PaperSize::B5,
        PaperSize::B6,
        PaperSize::UsLetter,
        PaperSize::UsLegal,
        PaperSize::HalfLetter,
        PaperSize::JuniorLegal,
        PaperSize::Executive,
        PaperSize::Tabloid,
        PaperSize::IndexCard,
        PaperSize::Slide16x9,
        PaperSize::Slide4x3,
        PaperSize::Square,
        PaperSize::PhoneTall,
    ];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperTemplate {
    #[default]
    Blank,
    RuledNarrow,
    RuledWide,
    Grid,
    Dotted,
    Cornell,
    MusicStaff,
    WeeklyPlanner,
    // Added in NoteTypeSys 1.0. Old archives never contain these, and unknown names are not written
    // by older versions, so the format stays compatible in both directions for existing templates.
    DottedFive,
    DottedSeven,
    Isometric,
    Hexagonal,
    LegalPad,
    TwoColumn,
    FlashcardGrid,
    DailyTimeBlock,
    MonthlyCalendar,
    HabitTracker,
    Kanban,
    Ledger,
    GrandStaff,
    GuitarTab,
    GuitarScore,
    Storyboard,
    SingleColumnMix,
    SingleColumn,
    ThreeColumn,
    Todos,
    MeetingAgenda,
    SwotAnalysis,
    ProductLaunchPlan,
    DailyActionItems,
    DailyPlanner,
    WeeklyPlannerMon,
    WeeklyPlannerSun,
    MonthlyPlannerSun,
    AllInOnePlanner,
    YearOverview,
    AdhdFocus,
    StudyPlanner,
    ExamPrep,
    DissertationPlanner,
    MealPlanner,
    GroceryList,
    BudgetPlanner,
    ExpenseTracker,
    BillTracker,
    WorkoutLog,
    TravelItinerary,
    BakingLog,
    MoodTracker,
    FoodDiary,
    SleepTracker,
    DreamJournal,
    GratitudeJournal,
    ReadingLog,
    GoalSetting,
    Fishbone,
    VennDiagram,
    SipocMap,
    MarketingFunnel,
    Retrospective,
    RoadmapTimeline,
    OkrBoard,
    EisenhowerMatrix,
    BusinessModelCanvas,
    MindMapStarter,
    FlowchartStarter,
    GanttChart,
    UserJourneyMap,
    CoordinatePlane,
    PolarGraph,
    NumberLine,
    HandwritingPractice,
    HanziGrid,
    GenkouYoushi,
    CalligraphySlant,
    RuledMedium,
    RuledMini,
    GreggRuled,
    PitmanRuled,
    EngineeringGrid,
    Graph1mm,
    Graph5mm,
    Graph10mm,
    GraphEighthIn,
    GraphQuarterIn,
    Dotted10mm,
    IsometricDotted,
    HexEighthIn,
    HexQuarterIn,
    HexHalfIn,
    HexOneIn,
    LinedTitle,
    CornellGrid,
    CornellDotted,
    SideNotes,
    OutlineNotes,
    LinesAndGrid,
    SlideNotes,
    ClassSchedule,
    AssignmentTracker,
    GradeTracker,
    SemesterOverview,
    TenMinutePlanner,
    PomodoroPlanner,
    VocabularyList,
    MistakeLog,
    ProblemSet,
    FormulaSheet,
    KwlChart,
    FrayerModel,
    LabReport,
    EssayPlanner,
    BookNotes,
    TodoPriority,
    BrainDump,
    WeeklyColumns,
    WeeklyHours,
    WeeklyReview,
    MonthlyLog,
    QuarterPlanner,
    FutureLog,
    YearInPixels,
    WaterTracker,
    SelfCare,
    MedicationLog,
    CycleTracker,
    RunningLog,
    WeightChart,
    FiveMinuteJournal,
    TravelJournal,
    MovieLog,
    RecipeCard,
    SubscriptionTracker,
    SavingsTracker,
    DebtPayoff,
    PackingList,
    CleaningPlanner,
    EventPlanner,
    MeetingNotes,
    ProjectBrief,
    SmartGoals,
    DecisionMatrix,
    ProsCons,
    TimeSheet,
    ContactList,
    ComicPanels,
    PhoneWireframe,
    BrowserWireframe,
    LeanCanvas,
    EmpathyMap,
    FiveWhys,
    FourGraphs,
    UnitCircle,
    SemiLog,
    LogLog,
    HangulGrid,
    LyricsChords,
    ChordCharts,
    DrumTab,
    RuledPlain,
}

impl PaperTemplate {
    pub fn line_spacing_mm(self) -> f32 {
        match self {
            PaperTemplate::RuledNarrow | PaperTemplate::RuledMedium | PaperTemplate::RuledPlain => {
                7.0
            }
            PaperTemplate::RuledMini => 5.0,
            PaperTemplate::RuledWide => 9.0,
            PaperTemplate::LegalPad => 8.7,
            PaperTemplate::GreggRuled => 8.5,
            PaperTemplate::PitmanRuled => 8.0,
            PaperTemplate::Grid | PaperTemplate::Graph5mm | PaperTemplate::EngineeringGrid => 5.0,
            PaperTemplate::Graph1mm => 1.0,
            PaperTemplate::Graph10mm | PaperTemplate::Dotted10mm => 10.0,
            PaperTemplate::GraphEighthIn | PaperTemplate::HexEighthIn => 3.175,
            PaperTemplate::GraphQuarterIn | PaperTemplate::HexQuarterIn => 6.35,
            PaperTemplate::HexHalfIn => 12.7,
            PaperTemplate::HexOneIn => 25.4,
            PaperTemplate::Dotted => 6.0,
            PaperTemplate::DottedFive => 5.0,
            PaperTemplate::DottedSeven => 7.0,
            PaperTemplate::Isometric | PaperTemplate::IsometricDotted => 6.0,
            PaperTemplate::Hexagonal => 7.0,
            PaperTemplate::Cornell
            | PaperTemplate::TwoColumn
            | PaperTemplate::SingleColumn
            | PaperTemplate::MeetingAgenda
            | PaperTemplate::SwotAnalysis => 8.0,
            PaperTemplate::SingleColumnMix | PaperTemplate::ThreeColumn => 7.5,
            PaperTemplate::Todos => 8.5,
            PaperTemplate::MusicStaff => 18.0,
            PaperTemplate::WeeklyPlanner => 10.0,
            _ => 8.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PaperTheme {
    Custom {
        background: RgbaColor,
        foreground: RgbaColor,
    },
    #[default]
    White,
    Cream,
    Dark,
}

impl PaperTheme {
    pub fn dark_paper(self) -> bool {
        let c = self.bg_color();
        u32::from(c.r) * 299 + u32::from(c.g) * 587 + u32::from(c.b) * 114 < 110_000
    }

    pub fn label(self) -> &'static str {
        match self {
            PaperTheme::Custom { .. } => "Custom",
            PaperTheme::White => "White",
            PaperTheme::Cream => "Cream",
            PaperTheme::Dark => "Dark",
        }
    }

    pub fn bg_color(self) -> RgbaColor {
        match self {
            PaperTheme::Custom { background, .. } => background,
            PaperTheme::White => RgbaColor::rgb(255, 255, 255),
            PaperTheme::Cream => RgbaColor::rgb(251, 247, 236),
            PaperTheme::Dark => RgbaColor::rgb(30, 32, 36),
        }
    }

    pub fn line_color(self) -> RgbaColor {
        match self {
            PaperTheme::Custom { foreground, .. } => foreground,
            PaperTheme::White => RgbaColor::rgb(214, 222, 232),
            PaperTheme::Cream => RgbaColor::rgb(218, 208, 188),
            PaperTheme::Dark => RgbaColor::rgb(64, 68, 78),
        }
    }

    pub fn margin_color(self) -> RgbaColor {
        match self {
            PaperTheme::Custom { foreground, .. } => foreground,
            PaperTheme::White => RgbaColor::rgb(235, 165, 165),
            PaperTheme::Cream => RgbaColor::rgb(220, 155, 145),
            PaperTheme::Dark => RgbaColor::rgb(130, 75, 80),
        }
    }

    pub const ALL: [PaperTheme; 3] = [PaperTheme::White, PaperTheme::Cream, PaperTheme::Dark];
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CoverStyle {
    Bright,
    Custom {
        background: RgbaColor,
        accent: RgbaColor,
    },
    Kraft,
    #[default]
    Navy,
    Forest,
    Burgundy,
    Charcoal,
    Cream,
    SlateBlue,
    NoCover,
}

impl CoverStyle {
    pub fn label(self) -> &'static str {
        match self {
            CoverStyle::Bright => "Bright",
            CoverStyle::Custom { .. } => "Custom",
            CoverStyle::Kraft => "Kraft Paper",
            CoverStyle::Navy => "Deep Navy",
            CoverStyle::Forest => "Forest Green",
            CoverStyle::Burgundy => "Burgundy",
            CoverStyle::Charcoal => "Charcoal",
            CoverStyle::Cream => "Warm Cream",
            CoverStyle::SlateBlue => "Slate Blue",
            CoverStyle::NoCover => "No Cover",
        }
    }

    pub fn colors(self) -> (RgbaColor, RgbaColor) {
        // (primary cover, spine accent)
        match self {
            CoverStyle::Bright => (
                RgbaColor::rgb(0x53, 0xD5, 0xF7),
                RgbaColor::rgb(0x0D, 0x9B, 0xBF),
            ),
            CoverStyle::Custom { background, accent } => (background, accent),
            CoverStyle::Kraft => (
                RgbaColor::rgb(0xB9, 0xA2, 0x7C),
                RgbaColor::rgb(0x8A, 0x76, 0x50),
            ),
            CoverStyle::Navy => (
                RgbaColor::rgb(0x23, 0x3A, 0x66),
                RgbaColor::rgb(0x0F, 0x1F, 0x3D),
            ),
            CoverStyle::Forest => (
                RgbaColor::rgb(0x2F, 0x6B, 0x4F),
                RgbaColor::rgb(0x17, 0x4A, 0x33),
            ),
            CoverStyle::Burgundy => (
                RgbaColor::rgb(0x7A, 0x27, 0x35),
                RgbaColor::rgb(0x53, 0x18, 0x24),
            ),
            CoverStyle::Charcoal => (
                RgbaColor::rgb(0x3A, 0x3D, 0x44),
                RgbaColor::rgb(0x20, 0x22, 0x27),
            ),
            CoverStyle::Cream => (
                RgbaColor::rgb(0xF1, 0xE9, 0xD2),
                RgbaColor::rgb(0xD7, 0xC9, 0xA0),
            ),
            CoverStyle::SlateBlue => (
                RgbaColor::rgb(0x5A, 0x6E, 0x91),
                RgbaColor::rgb(0x3A, 0x4B, 0x6B),
            ),
            CoverStyle::NoCover => (
                RgbaColor::rgb(0xFA, 0xFA, 0xF6),
                RgbaColor::rgb(0xE2, 0xE2, 0xDA),
            ),
        }
    }

    pub const ALL: [CoverStyle; 9] = [
        CoverStyle::Bright,
        CoverStyle::Kraft,
        CoverStyle::Navy,
        CoverStyle::Forest,
        CoverStyle::Burgundy,
        CoverStyle::Charcoal,
        CoverStyle::Cream,
        CoverStyle::SlateBlue,
        CoverStyle::NoCover,
    ];
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    #[default]
    Vertical,
    Horizontal,
}

/// Interactive hyperlink embedded in an imported PDF page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfLink {
    pub rect: Aabb,
    pub target_page_index: Option<usize>,
    pub external_uri: Option<String>,
}

/// Extracted text run from an imported PDF page (used for rendering fallback & instant search).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PdfTextSpan {
    /// Left end of the run and the top of its line, in millimetres on the page (y down).
    pub x_mm: f32,
    pub y_mm: f32,
    pub font_size_pt: f32,
    pub text: String,
    /// Width and height of the run, when its real position is known (0 for the old laid-out lines).
    #[serde(default)]
    pub width_mm: f32,
    #[serde(default)]
    pub height_mm: f32,
    /// Start of each character (and the end of the last) from `x_mm`; empty when unknown.
    #[serde(default)]
    pub offsets_mm: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageLayoutMode {
    #[default]
    #[serde(rename = "single_continuous", alias = "single")]
    Single,
    #[serde(rename = "two_page_continuous", alias = "two_page")]
    TwoPage,
    #[serde(rename = "cover_page_continuous", alias = "cover_page")]
    CoverPage,
}

impl PageLayoutMode {
    /// Group page indices into rows (each row has 1 or 2 page indices).
    #[cfg(test)]
    pub fn layout_rows(self, page_count: usize) -> Vec<Vec<usize>> {
        if page_count == 0 {
            return Vec::new();
        }
        match self {
            Self::Single => (0..page_count).map(|i| vec![i]).collect(),
            Self::TwoPage => (0..page_count)
                .step_by(2)
                .map(|i| {
                    if i + 1 < page_count {
                        vec![i, i + 1]
                    } else {
                        vec![i]
                    }
                })
                .collect(),
            Self::CoverPage => {
                let mut rows = vec![vec![0]];
                let mut i = 1;
                while i < page_count {
                    if i + 1 < page_count {
                        rows.push(vec![i, i + 1]);
                    } else {
                        rows.push(vec![i]);
                    }
                    i += 2;
                }
                rows
            }
        }
    }

    /// The pages that lie open together with `page`: the left or only one, and the right one.
    pub fn spread(self, page: usize, page_count: usize) -> (usize, Option<usize>) {
        let first = match self {
            Self::Single => page,
            Self::TwoPage => page - page % 2,
            Self::CoverPage if page == 0 => 0,
            Self::CoverPage => page - (page + 1) % 2,
        };
        let pair = self != Self::Single && (self == Self::TwoPage || first > 0);
        (first, Some(first + 1).filter(|b| pair && *b < page_count))
    }

    /// The first page after turning one leaf from `page`, or `None` at the ends.
    pub fn turned(self, page: usize, page_count: usize, forward: bool) -> Option<usize> {
        let (a, b) = self.spread(page, page_count);
        if forward {
            Some(b.unwrap_or(a) + 1).filter(|p| *p < page_count)
        } else {
            a.checked_sub(1).map(|p| self.spread(p, page_count).0)
        }
    }

    /// Whether a page without a neighbour lies on the right, as a cover does.
    pub fn alone_on_the_right(self, page: usize) -> bool {
        self == Self::CoverPage && page == 0
    }

    /// Flat row pairs `(first_page, optional_second_page)` avoiding inner `Vec` allocations per row.
    pub fn layout_row_pairs(self, page_count: usize) -> Vec<(usize, Option<usize>)> {
        if page_count == 0 {
            return Vec::new();
        }
        match self {
            Self::Single => (0..page_count).map(|i| (i, None)).collect(),
            Self::TwoPage => (0..page_count)
                .step_by(2)
                .map(|i| (i, (i + 1 < page_count).then_some(i + 1)))
                .collect(),
            Self::CoverPage => {
                let mut rows = Vec::with_capacity(1 + page_count.saturating_sub(1).div_ceil(2));
                rows.push((0, None));
                let mut i = 1;
                while i < page_count {
                    rows.push((i, (i + 1 < page_count).then_some(i + 1)));
                    i += 2;
                }
                rows
            }
        }
    }
}

/// Nested PDF bookmark / Table of Contents entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutlineItem {
    pub title: String,
    pub page_index: usize,
    pub children: Vec<OutlineItem>,
}

/// Add a child entry to `parent_path` (or root if `None`).
pub fn add_outline_child(
    items: &mut Vec<OutlineItem>,
    parent_path: Option<&[usize]>,
    title: String,
    page_index: usize,
) -> bool {
    let item = OutlineItem {
        title,
        page_index,
        children: Vec::new(),
    };
    match parent_path {
        None | Some([]) => {
            items.push(item);
            true
        }
        Some(path) => {
            if let Some(parent) = outline_mut_at(items, path) {
                parent.children.push(item);
                true
            } else {
                false
            }
        }
    }
}

pub fn outline_mut_at<'a>(
    items: &'a mut [OutlineItem],
    path: &[usize],
) -> Option<&'a mut OutlineItem> {
    let (&idx, rest) = path.split_first()?;
    let item = items.get_mut(idx)?;
    if rest.is_empty() {
        Some(item)
    } else {
        outline_mut_at(&mut item.children, rest)
    }
}

pub fn rename_outline_at(items: &mut [OutlineItem], path: &[usize], new_title: &str) -> bool {
    let trimmed = new_title.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(item) = outline_mut_at(items, path) {
        item.title = trimmed.to_string();
        true
    } else {
        false
    }
}

pub fn remove_outline_at(items: &mut Vec<OutlineItem>, path: &[usize]) -> Option<OutlineItem> {
    let (&idx, rest) = path.split_first()?;
    if rest.is_empty() {
        (idx < items.len()).then(|| items.remove(idx))
    } else {
        let parent = items.get_mut(idx)?;
        remove_outline_at(&mut parent.children, rest)
    }
}

pub fn move_outline_at(items: &mut [OutlineItem], path: &[usize], delta: isize) -> bool {
    let (&idx, rest) = match path.split_first() {
        Some(p) => p,
        None => return false,
    };
    if !rest.is_empty() {
        return items
            .get_mut(idx)
            .is_some_and(|p| move_outline_at(&mut p.children, rest, delta));
    }
    let target = idx as isize + delta;
    if target < 0 || (target as usize) >= items.len() || target as usize == idx {
        return false;
    }
    items.swap(idx, target as usize);
    true
}

/// Nest an outline item as the last child of its immediately preceding sibling.
pub fn indent_outline_at(items: &mut Vec<OutlineItem>, path: &[usize]) -> bool {
    let (&idx, rest) = match path.split_first() {
        Some(p) => p,
        None => return false,
    };
    if !rest.is_empty() {
        return items
            .get_mut(idx)
            .is_some_and(|p| indent_outline_at(&mut p.children, rest));
    }
    if idx == 0 || idx >= items.len() {
        return false;
    }
    let child = items.remove(idx);
    items[idx - 1].children.push(child);
    true
}

/// Promote a nested child up one level immediately after its parent.
pub fn outdent_outline_at(items: &mut Vec<OutlineItem>, path: &[usize]) -> bool {
    if path.len() < 2 {
        return false;
    }
    if path.len() > 2 {
        return items
            .get_mut(path[0])
            .is_some_and(|p| outdent_outline_at(&mut p.children, &path[1..]));
    }
    let parent_idx = path[0];
    let child_idx = path[1];
    let Some(parent) = items.get_mut(parent_idx) else {
        return false;
    };
    if child_idx >= parent.children.len() {
        return false;
    }
    let child = parent.children.remove(child_idx);
    items.insert(parent_idx + 1, child);
    true
}

#[cfg(test)]
pub fn flatten_outline_paths(items: &[OutlineItem]) -> Vec<(Vec<usize>, &OutlineItem)> {
    fn walk<'a>(
        items: &'a [OutlineItem],
        prefix: &mut Vec<usize>,
        out: &mut Vec<(Vec<usize>, &'a OutlineItem)>,
    ) {
        for (i, it) in items.iter().enumerate() {
            prefix.push(i);
            out.push((prefix.clone(), it));
            walk(&it.children, prefix, out);
            prefix.pop();
        }
    }
    let mut out = Vec::new();
    let mut prefix = Vec::new();
    walk(items, &mut prefix, &mut out);
    out
}

/// Metadata for an audio recording synced to handwritten strokes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioBookmark {
    pub id: Uuid,
    pub label: String,
    pub offset_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioClip {
    pub id: Uuid,
    pub asset_name: String,
    pub label: String,
    pub duration_ms: u64,
    pub created_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<AudioBookmark>,
}

mod arc_vec_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer, T: Serialize>(
        v: &Arc<Vec<T>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        v.as_ref().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        d: D,
    ) -> Result<Arc<Vec<T>>, D::Error> {
        Vec::<T>::deserialize(d).map(Arc::new)
    }
}

/// Watermark specification placed above or below page content.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WatermarkSpec {
    pub id: Uuid,
    pub text: Option<String>,
    pub image_asset: Option<String>,
    pub above_content: bool,
    pub rotation_deg: f32,
    pub opacity: f32,
    pub color: RgbaColor,
    pub font_size_pt: f32,
    pub scale: f32,
}

impl Default for WatermarkSpec {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            text: Some("CONFIDENTIAL".to_string()),
            image_asset: None,
            above_content: true,
            rotation_deg: -35.0,
            opacity: 0.28,
            color: RgbaColor::rgb(120, 128, 140),
            font_size_pt: 44.0,
            scale: 0.65,
        }
    }
}

/// Burned-in permanent area redaction rectangle in page-space millimeters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RedactionBox {
    pub id: Uuid,
    pub rect_mm: [f32; 4],
    pub fill_color: RgbaColor,
    pub overlay_text: String,
    pub applied: bool,
}

impl Default for RedactionBox {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            rect_mm: [0.0, 0.0, 10.0, 10.0],
            fill_color: RgbaColor::rgb(16, 16, 18),
            overlay_text: String::new(),
            applied: true,
        }
    }
}

impl RedactionBox {
    /// The words to write on the box, if somebody typed any. Earlier versions wrote "REDACTED" on
    /// every box by themselves; those boxes are plain now, too.
    pub fn label(&self) -> Option<&str> {
        let text = self.overlay_text.trim();
        (!text.is_empty() && text != "REDACTED").then_some(text)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichSpan {
    pub text: String,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strike: bool,
    #[serde(default)]
    pub code: bool,
    #[serde(default)]
    pub highlight: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DatabaseViewKind {
    #[default]
    Table,
    Board,
    Gallery,
    Calendar,
    List,
    Timeline,
    Chart,
}

impl DatabaseViewKind {
    pub const ALL: [Self; 7] = [
        Self::Table,
        Self::Board,
        Self::Gallery,
        Self::Calendar,
        Self::List,
        Self::Timeline,
        Self::Chart,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Board => "Board",
            Self::Gallery => "Gallery",
            Self::Calendar => "Calendar",
            Self::List => "List",
            Self::Timeline => "Timeline",
            Self::Chart => "Chart",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PropertyType {
    #[default]
    Text,
    Number,
    Select,
    MultiSelect,
    Date,
    Checkbox,
    Url,
    Email,
    Formula,
    Relation,
    Rollup,
}

impl PropertyType {
    pub const ALL: [Self; 11] = [
        Self::Text,
        Self::Number,
        Self::Select,
        Self::MultiSelect,
        Self::Date,
        Self::Checkbox,
        Self::Url,
        Self::Email,
        Self::Formula,
        Self::Relation,
        Self::Rollup,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Select => "Select",
            Self::MultiSelect => "Multi-select",
            Self::Date => "Date",
            Self::Checkbox => "Checkbox",
            Self::Url => "URL",
            Self::Email => "Email",
            Self::Formula => "Formula",
            Self::Relation => "Relation",
            Self::Rollup => "Rollup",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RollupAgg {
    #[default]
    Count,
    Sum,
    Avg,
    Min,
    Max,
    PercentChecked,
}

impl RollupAgg {
    pub const ALL: [Self; 6] = [
        Self::Count,
        Self::Sum,
        Self::Avg,
        Self::Min,
        Self::Max,
        Self::PercentChecked,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Count => "Count",
            Self::Sum => "Sum",
            Self::Avg => "Average",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::PercentChecked => "% Checked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyDef {
    pub id: Uuid,
    pub name: String,
    pub kind: PropertyType,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub formula: String,
    #[serde(default)]
    pub relation_target_db: Option<Uuid>,
    #[serde(default)]
    pub rollup_relation_prop: Option<Uuid>,
    #[serde(default)]
    pub rollup_target_prop: Option<Uuid>,
    #[serde(default)]
    pub rollup_agg: RollupAgg,
}

impl PropertyDef {
    pub fn new(name: impl Into<String>, kind: PropertyType) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            kind,
            options: Vec::new(),
            formula: String::new(),
            relation_target_db: None,
            rollup_relation_prop: None,
            rollup_target_prop: None,
            rollup_agg: RollupAgg::Count,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PropValue {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub number: f64,
    #[serde(default)]
    pub checked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub multi: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_rows: Vec<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DatabaseRow {
    pub id: Uuid,
    #[serde(default)]
    pub cells: std::collections::BTreeMap<Uuid, PropValue>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Uuid>,
}

impl DatabaseRow {
    pub fn new(cells: std::collections::BTreeMap<Uuid, PropValue>) -> Self {
        Self {
            id: Uuid::new_v4(),
            cells,
            body: String::new(),
            parent: None,
            dependencies: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterOp {
    Eq,
    Neq,
    Contains,
    Gt,
    Lt,
    IsChecked,
}

impl FilterOp {
    pub const ALL: [Self; 6] = [
        Self::Eq,
        Self::Neq,
        Self::Contains,
        Self::Gt,
        Self::Lt,
        Self::IsChecked,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::Neq => "≠",
            Self::Contains => "contains",
            Self::Gt => ">",
            Self::Lt => "<",
            Self::IsChecked => "checked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilterRule {
    pub prop_id: Uuid,
    pub op: FilterOp,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FilterGroup {
    #[serde(default)]
    pub any: bool,
    #[serde(default)]
    pub rules: Vec<FilterRule>,
    #[serde(default)]
    pub children: Vec<Self>,
}

impl FilterGroup {
    fn matches(&self, rule: &impl Fn(&FilterRule) -> bool) -> bool {
        if self.rules.is_empty() && self.children.is_empty() {
            return true;
        }
        let mut results = self
            .rules
            .iter()
            .map(rule)
            .chain(self.children.iter().map(|group| group.matches(rule)));
        if self.any {
            results.any(|result| result)
        } else {
            results.all(|result| result)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SortRule {
    pub prop_id: Uuid,
    pub ascending: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    pub id: Uuid,
    pub name: String,
    pub kind: DatabaseViewKind,
    #[serde(default)]
    pub filters: Vec<FilterRule>,
    #[serde(default)]
    pub match_any_filter: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filter_groups: Vec<FilterGroup>,
    #[serde(default)]
    pub sorts: Vec<SortRule>,
    #[serde(default)]
    pub group_by: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_value: Option<Uuid>,
    #[serde(default)]
    pub date_prop: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_properties: Vec<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RowButtonAction {
    ToggleCheckbox(Uuid),
    AddFromTemplate(Uuid),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowButton {
    pub label: String,
    pub action: RowButtonAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DatabaseSchema {
    pub id: Uuid,
    pub title: String,
    pub properties: Vec<PropertyDef>,
    pub rows: Vec<DatabaseRow>,
    pub views: Vec<SavedView>,
    #[serde(default)]
    pub active_view: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_templates: Vec<DatabaseRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_button: Option<RowButton>,
}

thread_local! {
    static FORMULA_CACHE: std::cell::RefCell<rustc_hash::FxHashMap<String, Result<std::sync::Arc<crate::engine::formula::Formula>, String>>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
}

fn parse_cached_formula(
    expr: &str,
) -> Result<std::sync::Arc<crate::engine::formula::Formula>, String> {
    FORMULA_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if let Some(cached) = cache.get(expr) {
            return cached.clone();
        }
        let res = crate::engine::formula::Formula::parse(expr).map(std::sync::Arc::new);
        if cache.len() >= 256 {
            let victims: Vec<_> = cache.keys().take(128).cloned().collect();
            for k in victims {
                cache.remove(&k);
            }
        }
        cache.insert(expr.to_owned(), res.clone());
        res
    })
}

/// Clear cached parsed database formulas on memory trim.
pub fn clear_formula_cache() {
    FORMULA_CACHE.with(|c| c.borrow_mut().clear());
}

impl DatabaseSchema {
    pub fn sample(title: impl Into<String>) -> Self {
        let title_p = PropertyDef::new("Title", PropertyType::Text);
        let mut status_p = PropertyDef::new("Status", PropertyType::Select);
        status_p.options = vec!["Todo".into(), "In Progress".into(), "Done".into()];
        let score_p = PropertyDef::new("Score", PropertyType::Number);
        let mut bonus_p = PropertyDef::new("Weighted", PropertyType::Formula);
        bonus_p.formula = "round(prop(\"Score\") * 1.15)".into();
        let date_p = PropertyDef::new("Due", PropertyType::Date);
        let done_p = PropertyDef::new("Done", PropertyType::Checkbox);
        let (tp, sp, np, _bp, dp, cp) = (
            title_p.id,
            status_p.id,
            score_p.id,
            bonus_p.id,
            date_p.id,
            done_p.id,
        );
        let mk_row = |name: &str, st: &str, sc: f64, dt: &str, ck: bool| {
            let mut cells = std::collections::BTreeMap::new();
            cells.insert(
                tp,
                PropValue {
                    text: name.into(),
                    ..Default::default()
                },
            );
            cells.insert(
                sp,
                PropValue {
                    text: st.into(),
                    ..Default::default()
                },
            );
            cells.insert(
                np,
                PropValue {
                    number: sc,
                    text: sc.to_string(),
                    ..Default::default()
                },
            );
            cells.insert(
                dp,
                PropValue {
                    text: dt.into(),
                    ..Default::default()
                },
            );
            cells.insert(
                cp,
                PropValue {
                    checked: ck,
                    ..Default::default()
                },
            );
            DatabaseRow::new(cells)
        };
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            properties: vec![title_p, status_p, score_p, bonus_p, date_p, done_p],
            rows: vec![
                mk_row("Spec Review", "Done", 95.0, "2026-11-28", true),
                mk_row("Workspace Sync", "In Progress", 80.0, "2026-11-29", false),
                mk_row("Release Checklist", "Todo", 70.0, "2026-12-01", false),
            ],
            views: vec![
                SavedView {
                    id: Uuid::new_v4(),
                    name: "All Rows".into(),
                    kind: DatabaseViewKind::Table,
                    filters: vec![],
                    match_any_filter: false,
                    filter_groups: Vec::new(),
                    sorts: vec![],
                    group_by: Some(sp),
                    date_prop: Some(dp),
                    chart_value: None,
                    hidden_properties: Vec::new(),
                },
                SavedView {
                    id: Uuid::new_v4(),
                    name: "Kanban".into(),
                    kind: DatabaseViewKind::Board,
                    filters: vec![],
                    match_any_filter: false,
                    filter_groups: Vec::new(),
                    sorts: vec![],
                    group_by: Some(sp),
                    date_prop: Some(dp),
                    chart_value: None,
                    hidden_properties: Vec::new(),
                },
                SavedView {
                    id: Uuid::new_v4(),
                    name: "Schedule".into(),
                    kind: DatabaseViewKind::Calendar,
                    filters: vec![],
                    match_any_filter: false,
                    filter_groups: Vec::new(),
                    sorts: vec![],
                    group_by: Some(sp),
                    date_prop: Some(dp),
                    chart_value: None,
                    hidden_properties: Vec::new(),
                },
            ],
            active_view: 0,
            row_templates: Vec::new(),
            row_button: None,
        }
    }

    pub fn display_cell(
        &self,
        all_dbs: &[DatabaseSchema],
        row_idx: usize,
        prop: &PropertyDef,
    ) -> String {
        let Some(row) = self.rows.get(row_idx) else {
            return String::new();
        };
        match prop.kind {
            PropertyType::Number => row
                .cells
                .get(&prop.id)
                .map(|v| {
                    if (v.number - v.number.round()).abs() < 1e-6 {
                        format!("{}", v.number.round() as i64)
                    } else {
                        format!("{:.2}", v.number)
                    }
                })
                .unwrap_or_default(),
            PropertyType::Checkbox => {
                if row.cells.get(&prop.id).is_some_and(|v| v.checked) {
                    "Yes".into()
                } else {
                    "No".into()
                }
            }
            PropertyType::MultiSelect => row
                .cells
                .get(&prop.id)
                .map(|v| v.multi.join(", "))
                .unwrap_or_default(),
            PropertyType::Formula => self.eval_formula(&prop.formula, row),
            PropertyType::Rollup => self.eval_rollup(all_dbs, row, prop),
            PropertyType::Relation => {
                let n = row
                    .cells
                    .get(&prop.id)
                    .map(|v| v.related_rows.len())
                    .unwrap_or(0);
                format!("{n} linked")
            }
            _ => row
                .cells
                .get(&prop.id)
                .map(|v| v.text.clone())
                .unwrap_or_default(),
        }
    }

    pub fn eval_formula(&self, expr: &str, row: &DatabaseRow) -> String {
        self.formula_value(expr, row).map_or_else(
            |error| format!("Formula error: {error}"),
            |value| value.display(),
        )
    }

    pub fn formula_value(
        &self,
        expr: &str,
        row: &DatabaseRow,
    ) -> Result<crate::engine::formula::Value, String> {
        use crate::engine::formula::Value;
        use std::cell::RefCell;
        use std::collections::HashMap;

        struct Evaluation<'a> {
            database: &'a DatabaseSchema,
            row: &'a DatabaseRow,
            formulas: RefCell<HashMap<Uuid, Option<Value>>>,
            error: RefCell<Option<String>>,
        }
        impl Evaluation<'_> {
            fn read(&self, name: &str, depth: u8) -> Option<Value> {
                if name == crate::engine::formula::ROW_ID_CONTEXT {
                    return Some(Value::Text(self.row.id.to_string()));
                }
                let property = self
                    .database
                    .properties
                    .iter()
                    .find(|property| property.name.eq_ignore_ascii_case(name))?;
                if property.kind == PropertyType::Formula {
                    if depth >= 12
                        || self
                            .formulas
                            .borrow()
                            .get(&property.id)
                            .is_some_and(Option::is_none)
                    {
                        *self.error.borrow_mut() = Some(format!(
                            "Circular or deeply nested property: {}",
                            property.name
                        ));
                        return None;
                    }
                    if let Some(value) = self.formulas.borrow().get(&property.id) {
                        return value.clone();
                    }
                    self.formulas.borrow_mut().insert(property.id, None);
                    let value = match parse_cached_formula(&property.formula)
                        .and_then(|formula| formula.evaluate(&|name| self.read(name, depth + 1)))
                    {
                        Ok(value) => value,
                        Err(error) => {
                            *self.error.borrow_mut() = Some(format!("{}: {error}", property.name));
                            Value::Empty
                        }
                    };
                    self.formulas
                        .borrow_mut()
                        .insert(property.id, Some(value.clone()));
                    return Some(value);
                }
                let cell = self.row.cells.get(&property.id)?;
                Some(match property.kind {
                    PropertyType::Number => Value::Number(cell.number),
                    PropertyType::Checkbox => Value::Bool(cell.checked),
                    PropertyType::MultiSelect => {
                        Value::List(cell.multi.iter().cloned().map(Value::Text).collect())
                    }
                    PropertyType::Relation => Value::List(
                        cell.related_rows
                            .iter()
                            .map(|id| Value::Text(id.to_string()))
                            .collect(),
                    ),
                    PropertyType::Date => Value::parse_date(&cell.text)
                        .unwrap_or_else(|| Value::Text(cell.text.clone())),
                    _ => Value::Text(cell.text.clone()),
                })
            }
        }
        if expr.trim().is_empty() {
            return Ok(Value::Empty);
        }
        let parsed = parse_cached_formula(expr);
        let state = Evaluation {
            database: self,
            row,
            formulas: RefCell::default(),
            error: RefCell::default(),
        };
        parsed
            .and_then(|formula| formula.evaluate(&|name| state.read(name, 0)))
            .and_then(|value| state.error.into_inner().map_or(Ok(value), Err))
    }

    pub fn eval_rollup(
        &self,
        all_dbs: &[DatabaseSchema],
        row: &DatabaseRow,
        prop: &PropertyDef,
    ) -> String {
        let Some(rel_id) = prop.rollup_relation_prop else {
            return "0".into();
        };
        let Some(rel_prop) = self.properties.iter().find(|p| p.id == rel_id) else {
            return "0".into();
        };
        let Some(target_db_id) = rel_prop.relation_target_db else {
            return "0".into();
        };
        let Some(target_db) = all_dbs.iter().find(|d| d.id == target_db_id) else {
            return "0".into();
        };
        let linked_ids = row
            .cells
            .get(&rel_id)
            .map(|c| c.related_rows.as_slice())
            .unwrap_or(&[]);
        let target_rows: Vec<&DatabaseRow> = if linked_ids.len() > 8 {
            let linked_set: rustc_hash::FxHashSet<Uuid> = linked_ids.iter().copied().collect();
            target_db
                .rows
                .iter()
                .filter(|r| linked_set.contains(&r.id))
                .collect()
        } else {
            target_db
                .rows
                .iter()
                .filter(|r| linked_ids.contains(&r.id))
                .collect()
        };
        if matches!(prop.rollup_agg, RollupAgg::Count) {
            return target_rows.len().to_string();
        }
        let Some(tprop_id) = prop.rollup_target_prop else {
            return target_rows.len().to_string();
        };
        if target_rows.is_empty() {
            return "0".into();
        }
        match prop.rollup_agg {
            RollupAgg::Count => target_rows.len().to_string(),
            RollupAgg::PercentChecked => {
                let ck = target_rows
                    .iter()
                    .filter(|r| r.cells.get(&tprop_id).is_some_and(|c| c.checked))
                    .count();
                format!("{}%", (ck * 100) / target_rows.len().max(1))
            }
            agg => {
                let nums: Vec<f64> = target_rows
                    .iter()
                    .filter_map(|r| {
                        r.cells
                            .get(&tprop_id)
                            .map(|c| c.number)
                            .filter(|n| n.is_finite())
                    })
                    .collect();
                if nums.is_empty() {
                    return "0".into();
                }
                let val = match agg {
                    RollupAgg::Sum => nums.iter().sum::<f64>(),
                    RollupAgg::Avg => nums.iter().sum::<f64>() / nums.len() as f64,
                    RollupAgg::Min => nums.iter().copied().fold(f64::INFINITY, f64::min),
                    RollupAgg::Max => nums.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    _ => 0.0,
                };
                if (val - val.round()).abs() < 1e-6 {
                    format!("{}", val.round() as i64)
                } else {
                    format!("{val:.2}")
                }
            }
        }
    }

    pub fn filtered_sorted_row_indices(
        &self,
        all_dbs: &[DatabaseSchema],
        view_idx: usize,
    ) -> Vec<usize> {
        let Some(view) = self.views.get(view_idx) else {
            return (0..self.rows.len()).collect();
        };
        let properties: rustc_hash::FxHashMap<_, _> = self
            .properties
            .iter()
            .map(|property| (property.id, property))
            .collect();
        let mut contains_low: rustc_hash::FxHashMap<usize, String> =
            rustc_hash::FxHashMap::default();
        fn collect_group_needles(g: &FilterGroup, map: &mut rustc_hash::FxHashMap<usize, String>) {
            for r in &g.rules {
                if r.op == FilterOp::Contains {
                    let key = (r as *const FilterRule) as usize;
                    map.insert(key, r.value.trim().to_lowercase());
                }
            }
            for child in &g.children {
                collect_group_needles(child, map);
            }
        }
        for r in &view.filters {
            if r.op == FilterOp::Contains {
                let key = (r as *const FilterRule) as usize;
                contains_low.insert(key, r.value.trim().to_lowercase());
            }
        }
        for g in &view.filter_groups {
            collect_group_needles(g, &mut contains_low);
        }
        let mut out: Vec<usize> = (0..self.rows.len())
            .filter(|&ri| {
                let matches_rule = |rule: &FilterRule| {
                    let Some(property) = properties.get(&rule.prop_id) else {
                        return true;
                    };
                    let cell = self.rows[ri].cells.get(&property.id);
                    let value = rule.value.trim();
                    if rule.op == FilterOp::IsChecked {
                        return cell.is_some_and(|cell| cell.checked);
                    }
                    if matches!(rule.op, FilterOp::Gt | FilterOp::Lt) {
                        let actual = if property.kind == PropertyType::Number {
                            cell.map(|cell| cell.number)
                        } else {
                            self.display_cell(all_dbs, ri, property).parse().ok()
                        };
                        return actual.zip(value.parse::<f64>().ok()).is_some_and(
                            |(actual, target)| {
                                if rule.op == FilterOp::Gt {
                                    actual > target
                                } else {
                                    actual < target
                                }
                            },
                        );
                    }
                    let display = self.display_cell(all_dbs, ri, property);
                    match rule.op {
                        FilterOp::Eq => display.eq_ignore_ascii_case(value),
                        FilterOp::Neq => !display.eq_ignore_ascii_case(value),
                        FilterOp::Contains => {
                            let key = (rule as *const FilterRule) as usize;
                            let needle = contains_low.get(&key).map(String::as_str).unwrap_or("");
                            display.to_lowercase().contains(needle)
                        }
                        _ => false,
                    }
                };
                let mut results = view.filters.iter().map(matches_rule).chain(
                    view.filter_groups
                        .iter()
                        .map(|group| group.matches(&matches_rule)),
                );
                if view.match_any_filter
                    && (!view.filters.is_empty() || !view.filter_groups.is_empty())
                {
                    results.any(|result| result)
                } else {
                    results.all(|result| result)
                }
            })
            .collect();
        for sort in view.sorts.iter().rev() {
            if let Some(property) = properties.get(&sort.prop_id) {
                let keys: rustc_hash::FxHashMap<_, _> = out
                    .iter()
                    .map(|&row| {
                        let value = self.display_cell(all_dbs, row, property);
                        (
                            row,
                            (
                                value.parse::<f64>().ok().filter(|value| value.is_finite()),
                                value.to_lowercase(),
                            ),
                        )
                    })
                    .collect();
                out.sort_by(|a, b| {
                    let a = &keys[a];
                    let b = &keys[b];
                    let order = match (a.0, b.0) {
                        (Some(a), Some(b)) => a.total_cmp(&b),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        _ => a.1.cmp(&b.1),
                    };
                    if sort.ascending {
                        order
                    } else {
                        order.reverse()
                    }
                });
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockKind {
    #[default]
    Paragraph,
    Heading,
    Task,
    Toggle,
    Callout,
    Columns,
    Table,
    InlineDatabase,
    Bullet,
    Code,
    Numbered,
    Quote,
    Divider,
    Equation,
    Bookmark,
    TableOfContents,
    Image,
    File,
    Audio,
    Pdf,
    Video,
    LinkToPage,
    Breadcrumb,
}

impl BlockKind {
    pub const ALL: [Self; 23] = [
        Self::Paragraph,
        Self::Heading,
        Self::Task,
        Self::Toggle,
        Self::Callout,
        Self::Columns,
        Self::Table,
        Self::InlineDatabase,
        Self::Bullet,
        Self::Code,
        Self::Numbered,
        Self::Quote,
        Self::Divider,
        Self::Equation,
        Self::Bookmark,
        Self::TableOfContents,
        Self::Image,
        Self::File,
        Self::Audio,
        Self::Pdf,
        Self::Video,
        Self::LinkToPage,
        Self::Breadcrumb,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Paragraph => "Paragraph",
            Self::Heading => "Heading",
            Self::Task => "Task",
            Self::Toggle => "Toggle",
            Self::Callout => "Callout",
            Self::Columns => "Columns",
            Self::Table => "Table",
            Self::InlineDatabase => "Inline Database",
            Self::Bullet => "Bullet",
            Self::Code => "Code",
            Self::Numbered => "Numbered list",
            Self::Quote => "Quote",
            Self::Divider => "Divider",
            Self::Equation => "Equation",
            Self::Bookmark => "Bookmark",
            Self::TableOfContents => "Table of contents",
            Self::Image => "Image",
            Self::File => "File attachment",
            Self::Audio => "Audio (WAV)",
            Self::Pdf => "PDF",
            Self::Video => "Video",
            Self::LinkToPage => "Link to page",
            Self::Breadcrumb => "Breadcrumb",
        }
    }
}

/// A view embedded in a different notebook from its source database.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkedDatabase {
    pub notebook_id: Uuid,
    pub database_id: Uuid,
    #[serde(default)]
    pub views: Vec<SavedView>,
    #[serde(default)]
    pub active_view: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageBlock {
    pub id: Uuid,
    pub kind: BlockKind,
    pub text: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub checked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<RichSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_group_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_database: Option<LinkedDatabase>,
}

impl PageBlock {
    pub fn new(kind: BlockKind) -> Self {
        let rows = if kind == BlockKind::Table {
            vec![vec![String::new(); 2]; 2]
        } else {
            Vec::new()
        };
        Self {
            id: Uuid::new_v4(),
            kind,
            text: String::new(),
            detail: String::new(),
            checked: false,
            rows,
            spans: Vec::new(),
            sync_group_id: None,
            database_id: None,
            linked_database: None,
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}
fn arc_vec_is_empty<T>(v: &std::sync::Arc<Vec<T>>) -> bool {
    v.is_empty()
}

/// Editable graphical Chemistry Molecule diagram placed directly on a canvas page (C022/G047).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChemAtomNode {
    pub symbol: String,
    /// Position in normalized local coordinates `(0.0..=1.0, 0.0..=1.0)` inside the object box.
    pub nx: f32,
    pub ny: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChemBondEdge {
    pub a: usize,
    pub b: usize,
    /// Bond order: 1 = single, 2 = double, 3 = triple.
    pub order: u8,
}

/// Editable graphical notation object rendered directly on a canvas page (C022/G047).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CanvasNotationKind {
    MusicStaff(crate::engine::notation::MusicStaff),
    ChemMolecule {
        title: String,
        atoms: Vec<ChemAtomNode>,
        bonds: Vec<ChemBondEdge>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasNotationObject {
    pub id: Uuid,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub kind: CanvasNotationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_id: Option<Uuid>,
}

/// Interactive Smart Paper Form Field placed on a page template (C023/G048).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SmartFieldKind {
    Checkbox {
        checked: bool,
    },
    TextInput {
        value: String,
    },
    DateField {
        iso_date: String,
    },
    StudyTimer {
        target_secs: u32,
        elapsed_secs: u32,
        running: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartPaperField {
    pub id: Uuid,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub kind: SmartFieldKind,
}

/// A single discrete page in a notebook or annotated PDF.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<PageBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_page_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    pub id: Uuid,
    pub width_mm: f32,
    pub height_mm: f32,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub rotation_deg: u16, // 0, 90, 180, 270
    pub template: PaperTemplate,
    /// Which generation of drawings `template` means; see [`super::templates::LOOK`].
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub paper_look: u8,
    pub theme: PaperTheme,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bookmarked: bool,
    /// Optional 0-based page index into `assets/source.pdf`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_page_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_asset: Option<String>,
    /// Optional rendered background raster asset name inside `assets/`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_asset: Option<String>,
    #[serde(
        default,
        with = "arc_vec_serde",
        skip_serializing_if = "arc_vec_is_empty"
    )]
    pub pdf_text_spans: std::sync::Arc<Vec<PdfTextSpan>>,
    #[serde(
        default,
        with = "arc_vec_serde",
        skip_serializing_if = "arc_vec_is_empty"
    )]
    pub pdf_links: std::sync::Arc<Vec<PdfLink>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<Stroke>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<VectorShape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_boxes: Vec<TextBox>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PageImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tape_strips: Vec<TapeStrip>,
    /// How the flowchart connectors on this page are glued to its shapes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connector_links: Vec<super::connectors::ConnLink>,
    /// Answers Math Assist wrote on this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub math_results: Vec<super::ink::MathResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sticky_notes: Vec<StickyNote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recognized_ink: Vec<RecognizedInkSpan>,
    /// Text found by OCR on pictures and scanned pages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ocr_spans: Vec<super::ink::OcrSpan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_markups: Vec<TextMarkup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pdf_text_overrides: Vec<PdfTextOverride>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hyperlinks: Vec<PageHyperlink>,
    #[serde(default)]
    pub scale: crate::model::measurements::PageScale,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scale_viewports: Vec<crate::model::measurements::ScaleViewport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<crate::model::measurements::Measurement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_fill: Option<RgbaColor>,
    /// Non-destructive crop margins `[left, top, right, bottom]` in millimeters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_margins_mm: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub watermarks: Vec<WatermarkSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redactions: Vec<RedactionBox>,
    /// Graphical Music Staff & Chemistry Molecule objects rendered directly on the canvas (C022).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub canvas_notations: Vec<CanvasNotationObject>,
    /// Interactive Smart Paper form fields (checkboxes, text, date, study timer) on this page (C023).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub smart_fields: Vec<SmartPaperField>,
    #[serde(skip)]
    pub dirty_gen: u64,
    #[serde(skip)]
    pub ink_rev: u64,
    #[serde(skip)]
    pub shape_rev: u64,
}

impl Default for Page {
    fn default() -> Self {
        Self::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White)
    }
}

impl Page {
    #[inline]
    pub fn bump_dirty(&mut self) {
        self.dirty_gen = self.dirty_gen.wrapping_add(1);
    }

    #[inline]
    pub fn bump_ink(&mut self) {
        self.ink_rev = self.ink_rev.wrapping_add(1);
        self.dirty_gen = self.dirty_gen.wrapping_add(1);
    }

    #[inline]
    pub fn bump_shape(&mut self) {
        self.shape_rev = self.shape_rev.wrapping_add(1);
        self.dirty_gen = self.dirty_gen.wrapping_add(1);
    }

    /// O(1) structural signature for change detection (safe even under direct field mutation tests).
    pub fn quick_sig(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x100000001b3);
        };
        mix(self.width_mm.to_bits() as u64);
        mix(self.height_mm.to_bits() as u64);
        mix(self.rotation_deg as u64);
        mix(self.bookmarked as u64);
        {
            use std::hash::{Hash, Hasher};
            let mut dh = rustc_hash::FxHasher::default();
            std::mem::discriminant(&self.template).hash(&mut dh);
            std::mem::discriminant(&self.theme).hash(&mut dh);
            mix(dh.finish());
        }
        mix(self.dirty_gen);
        mix(self.ink_rev);
        mix(self.shape_rev);
        mix(self.strokes.len() as u64);
        if let Some(s) = self.strokes.first() {
            mix(s.id.as_u128() as u64);
            mix(std::sync::Arc::as_ptr(&s.samples) as u64);
            mix(u32::from_le_bytes([s.color.r, s.color.g, s.color.b, s.color.a]) as u64);
            mix(s.base_width_mm.to_bits() as u64);
        }
        if self.strokes.len() > 1 {
            if let Some(s) = self.strokes.last() {
                mix(s.id.as_u128() as u64);
                mix(std::sync::Arc::as_ptr(&s.samples) as u64);
                mix(u32::from_le_bytes([s.color.r, s.color.g, s.color.b, s.color.a]) as u64);
                mix(s.base_width_mm.to_bits() as u64);
            }
            if self.strokes.len() > 2 {
                let mid = &self.strokes[self.strokes.len() / 2];
                mix(mid.id.as_u128() as u64);
                mix(
                    u32::from_le_bytes([mid.color.r, mid.color.g, mid.color.b, mid.color.a]) as u64,
                );
            }
        }
        mix(self.shapes.len() as u64);
        if let Some(sh) = self.shapes.first() {
            mix(sh.id.as_u128() as u64);
        }
        if let Some(sh) = self.shapes.last() {
            mix(sh.id.as_u128() as u64);
        }
        mix(self.text_boxes.len() as u64);
        mix(self.images.len() as u64);
        mix(self.tape_strips.len() as u64);
        mix(self.connector_links.len() as u64);
        mix(self.math_results.len() as u64);
        mix(self.sticky_notes.len() as u64);
        mix(self.recognized_ink.len() as u64);
        mix(self.ocr_spans.len() as u64);
        for o in &self.ocr_spans {
            mix(o.text.len() as u64);
        }
        mix(self.text_markups.len() as u64);
        mix(self.pdf_text_overrides.len() as u64);
        mix(self.hyperlinks.len() as u64);
        mix(self.pdf_links.len() as u64);
        mix(self.pdf_text_spans.len() as u64);
        mix(self.measurements.len() as u64);
        mix(self.scale_viewports.len() as u64);
        mix(self.scale.real_units_per_mm.to_bits());
        mix(self.watermarks.len() as u64);
        mix(self.redactions.len() as u64);
        h
    }

    pub fn is_landscape(&self) -> bool {
        self.width_mm > self.height_mm
    }

    /// Turn the page on its side (width and height swap). Content is not moved.
    pub fn set_landscape(&mut self, landscape: bool) {
        if landscape != self.is_landscape() {
            std::mem::swap(&mut self.width_mm, &mut self.height_mm);
            self.bump_dirty();
        }
    }

    /// The named paper size this page matches (within 1 mm), or A4 for custom sizes.
    pub fn paper_size(&self) -> PaperSize {
        let (w, h) = (
            self.width_mm.min(self.height_mm),
            self.width_mm.max(self.height_mm),
        );
        PaperSize::ALL
            .into_iter()
            .find(|s| {
                let (sw, sh) = s.dimensions_mm();
                (sw.min(sh) - w).abs() < 1.0 && (sw.max(sh) - h).abs() < 1.0
            })
            .unwrap_or(PaperSize::A4)
    }

    pub fn new(size: PaperSize, template: PaperTemplate, theme: PaperTheme) -> Self {
        let (w, h) = size.dimensions_mm();
        Self {
            id: Uuid::new_v4(),
            width_mm: w,
            height_mm: h,
            rotation_deg: 0,
            template,
            paper_look: super::templates::LOOK,
            theme,
            bookmarked: false,
            pdf_page_index: None,
            pdf_asset: None,
            background_asset: None,
            pdf_text_spans: std::sync::Arc::new(Vec::new()),
            pdf_links: std::sync::Arc::new(Vec::new()),
            strokes: Vec::new(),
            shapes: Vec::new(),
            text_boxes: Vec::new(),
            images: Vec::new(),
            tape_strips: Vec::new(),
            connector_links: Vec::new(),
            math_results: Vec::new(),
            sticky_notes: Vec::new(),
            recognized_ink: Vec::new(),
            ocr_spans: Vec::new(),
            text_markups: Vec::new(),
            pdf_text_overrides: Vec::new(),
            hyperlinks: Vec::new(),
            scale: Default::default(),
            scale_viewports: Vec::new(),
            measurements: Vec::new(),
            margin_fill: None,
            crop_margins_mm: None,
            watermarks: Vec::new(),
            redactions: Vec::new(),
            canvas_notations: Vec::new(),
            smart_fields: Vec::new(),
            blocks: Vec::new(),
            parent_page_id: None,
            collapsed: false,
            dirty_gen: 0,
            ink_rev: 0,
            shape_rev: 0,
        }
    }

    /// Change the paper to `template` as it is drawn today.
    pub fn set_template(&mut self, template: PaperTemplate) {
        self.template = template;
        self.paper_look = super::templates::LOOK;
    }

    pub fn new_whiteboard(template: PaperTemplate, theme: PaperTheme) -> Self {
        Self {
            id: Uuid::new_v4(),
            width_mm: 2400.0,
            height_mm: 1600.0,
            rotation_deg: 0,
            template,
            paper_look: super::templates::LOOK,
            theme,
            bookmarked: false,
            pdf_page_index: None,
            pdf_asset: None,
            background_asset: None,
            pdf_text_spans: std::sync::Arc::new(Vec::new()),
            pdf_links: std::sync::Arc::new(Vec::new()),
            strokes: Vec::new(),
            shapes: Vec::new(),
            text_boxes: Vec::new(),
            images: Vec::new(),
            tape_strips: Vec::new(),
            connector_links: Vec::new(),
            math_results: Vec::new(),
            sticky_notes: Vec::new(),
            recognized_ink: Vec::new(),
            ocr_spans: Vec::new(),
            text_markups: Vec::new(),
            pdf_text_overrides: Vec::new(),
            hyperlinks: Vec::new(),
            scale: Default::default(),
            scale_viewports: Vec::new(),
            measurements: Vec::new(),
            margin_fill: None,
            crop_margins_mm: None,
            watermarks: Vec::new(),
            redactions: Vec::new(),
            canvas_notations: Vec::new(),
            smart_fields: Vec::new(),
            blocks: Vec::new(),
            parent_page_id: None,
            collapsed: false,
            dirty_gen: 0,
            ink_rev: 0,
            shape_rev: 0,
        }
    }

    pub fn effective_dimensions_mm(&self) -> (f32, f32) {
        if self.rotation_deg == 90 || self.rotation_deg == 270 {
            (self.height_mm, self.width_mm)
        } else {
            (self.width_mm, self.height_mm)
        }
    }

    /// A clockwise quarter turn of the whole page (see `model::pageops`).
    pub fn rotate_90(&mut self) {
        self.rotate_cw();
    }

    /// Every object on the page with the area it covers, in millimetres.
    pub fn object_areas(&self) -> Vec<(Uuid, crate::model::ink::Aabb)> {
        let mut out = Vec::new();
        out.extend(self.strokes.iter().map(|o| (o.id, o.aabb)));
        out.extend(self.shapes.iter().map(|o| (o.id, o.aabb())));
        out.extend(self.text_boxes.iter().map(|o| (o.id, o.aabb())));
        out.extend(self.sticky_notes.iter().map(|o| (o.id, o.aabb())));
        out.extend(self.images.iter().map(|o| (o.id, o.aabb())));
        out.extend(self.tape_strips.iter().map(|o| (o.id, o.aabb())));
        out
    }

    pub fn clear_annotations(&mut self) {
        self.strokes.clear();
        self.shapes.clear();
        self.text_boxes.clear();
        self.images.clear();
        self.tape_strips.clear();
        self.connector_links.clear();
        self.math_results.clear();
        self.sticky_notes.clear();
        self.recognized_ink.clear();
        self.ocr_spans.clear();
        self.text_markups.clear();
        self.pdf_text_overrides.clear();
        self.hyperlinks.clear();
        self.measurements.clear();
        self.bump_ink();
        self.bump_shape();
    }

    pub fn searchable_text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            for value in [&block.text, &block.detail]
                .into_iter()
                .chain(block.rows.iter().flatten())
            {
                out.push_str(value);
                out.push('\n');
            }
        }
        for tb in &self.text_boxes {
            out.push_str(&tb.text);
            out.push('\n');
        }
        for sn in &self.sticky_notes {
            if !sn.title.is_empty() {
                out.push_str(&sn.title);
                out.push(' ');
            }
            out.push_str(&sn.text);
            out.push('\n');
        }
        for im in &self.images {
            if let Some(ref txt) = im.ocr_text
                && !txt.is_empty()
            {
                out.push_str(txt);
                out.push('\n');
            }
            if let Some(ref tex) = im.latex_source
                && !tex.is_empty()
            {
                out.push_str(tex);
                out.push('\n');
            }
        }
        for tm in &self.text_markups {
            if !tm.note.is_empty() {
                out.push_str(&tm.note);
                out.push('\n');
            }
        }
        for ov in &self.pdf_text_overrides {
            out.push_str(&ov.replacement_text);
            out.push('\n');
        }
        for rk in &self.recognized_ink {
            out.push_str(&rk.text);
            out.push('\n');
        }
        for span in self.pdf_text_spans.iter() {
            let trimmed = span.text.trim();
            if !trimmed.is_empty() {
                out.push_str(trimmed);
                out.push(' ');
            }
        }
        for span in &self.ocr_spans {
            let trimmed = span.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cx = (span.bounds.min_x + span.bounds.max_x) * 0.5;
            let cy = (span.bounds.min_y + span.bounds.max_y) * 0.5;
            let covered_by_native = self.pdf_text_spans.iter().any(|nat| {
                let h = if nat.height_mm > 0.0 {
                    nat.height_mm
                } else {
                    (nat.font_size_pt * 0.38).max(2.5)
                };
                let w = if nat.width_mm > 0.0 {
                    nat.width_mm
                } else {
                    (nat.text.len() as f32 * nat.font_size_pt * 0.22).max(3.0)
                };
                cx >= nat.x_mm - 1.5
                    && cx <= nat.x_mm + w + 1.5
                    && cy >= nat.y_mm - 1.5
                    && cy <= nat.y_mm + h + 1.5
            });
            if !covered_by_native {
                out.push_str(trimmed);
                out.push('\n');
            }
        }
        for m in &self.measurements {
            if let Some(cap) = &m.custom_caption {
                out.push_str(cap);
                out.push('\n');
            }
        }
        out
    }
}

/// Keep outgoing link destinations stable while a page is in the bin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletedPage {
    pub index: usize,
    pub page: Page,
    pub link_targets: Vec<Option<Uuid>>,
}

/// Complete notebook, whiteboard, text document, or annotated PDF document.
/// Custom cover inscription & symbol badge rendered on library cards and exported PDF covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverInscription {
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_inscription_pos")]
    pub position: String,
    #[serde(default = "default_inscription_size")]
    pub size: String,
    #[serde(default = "default_inscription_color")]
    pub color: RgbaColor,
    #[serde(default = "default_true_val")]
    pub backdrop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

fn default_inscription_pos() -> String {
    "middle".to_owned()
}
fn default_inscription_size() -> String {
    "medium".to_owned()
}
fn default_inscription_color() -> RgbaColor {
    RgbaColor::rgb(28, 30, 38)
}
fn default_true_val() -> bool {
    true
}

impl Default for CoverInscription {
    fn default() -> Self {
        Self {
            text: String::new(),
            position: default_inscription_pos(),
            size: default_inscription_size(),
            color: default_inscription_color(),
            backdrop: true,
            symbol: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Notebook {
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub kind: DocumentKind,
    #[serde(default = "default_workspace_name")]
    pub workspace: String,
    pub folder_id: Option<Uuid>,
    pub cover: CoverStyle,
    pub default_size: PaperSize,
    pub default_template: PaperTemplate,
    pub default_theme: PaperTheme,
    pub scroll_direction: ScrollDirection,
    #[serde(default)]
    pub layout_mode: PageLayoutMode,
    pub favorite: bool,
    pub trashed: bool,
    pub created_at: DateTime<Utc>,
    pub modified_at: DateTime<Utc>,
    pub tags: Vec<String>,
    pub is_pdf_document: bool,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub flow_text: String,
    /// Run-length encoded per-character styles for `flow_text`.
    #[serde(default)]
    pub flow_attrs: crate::engine::richtext::AttrRuns,
    #[serde(default)]
    pub flow_meta: crate::engine::richtext::FlowMeta,
    /// Page size, margins, columns, header and footer of a text document.
    #[serde(default)]
    pub page_setup: crate::engine::pagesetup::PageSetup,
    #[serde(default)]
    pub outline: Vec<OutlineItem>,
    #[serde(default)]
    pub audio_clips: Vec<AudioClip>,
    pub pages: Vec<Page>,
    #[serde(default)]
    pub deleted_pages: Vec<DeletedPage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<crate::model::layers::DocLayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_layer_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_layer_id: Option<Uuid>,
    /// Optional BCP-47 language tag for this `.notesysnote` (e.g. `"de-CH"`, `"ja"`, `"ar"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub frontmatter: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub yaml_raw: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<DatabaseSchema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_subtitle: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::engine::wordcraft::WordDocumentData::is_default"
    )]
    pub word_data: crate::engine::wordcraft::WordDocumentData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_inscription: Option<CoverInscription>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub pdf_form_values: std::collections::BTreeMap<String, String>,
}

fn default_workspace_name() -> String {
    "Personal".into()
}

impl Default for Notebook {
    fn default() -> Self {
        Self::new(
            "Untitled",
            None,
            CoverStyle::Navy,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        )
    }
}

impl Notebook {
    pub fn new(
        title: impl Into<String>,
        folder_id: Option<Uuid>,
        cover: CoverStyle,
        size: PaperSize,
        template: PaperTemplate,
        theme: PaperTheme,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            kind: DocumentKind::Notebook,
            workspace: default_workspace_name(),
            folder_id,
            cover,
            default_size: size,
            default_template: template,
            default_theme: theme,
            scroll_direction: ScrollDirection::Vertical,
            layout_mode: PageLayoutMode::Single,
            favorite: false,
            trashed: false,
            created_at: now,
            modified_at: now,
            tags: Vec::new(),
            is_pdf_document: false,
            revision: 1,
            flow_text: String::new(),
            flow_attrs: Vec::new(),
            flow_meta: Default::default(),
            page_setup: Default::default(),
            outline: Vec::new(),
            audio_clips: Vec::new(),
            deleted_pages: Vec::new(),
            layers: Vec::new(),
            active_layer_id: None,
            focus_layer_id: None,
            language: None,
            frontmatter: std::collections::BTreeMap::new(),
            yaml_raw: String::new(),
            databases: Vec::new(),
            page_icon: None,
            page_cover: None,
            page_subtitle: None,
            word_data: crate::engine::wordcraft::WordDocumentData::default(),
            cover_inscription: None,
            pdf_form_values: std::collections::BTreeMap::new(),
            pages: vec![Page::new(size, template, theme)],
        }
    }

    pub fn new_whiteboard(title: impl Into<String>, folder_id: Option<Uuid>) -> Self {
        let mut nb = Self::new(
            title,
            folder_id,
            CoverStyle::SlateBlue,
            PaperSize::Custom,
            PaperTemplate::Dotted,
            PaperTheme::White,
        );
        nb.kind = DocumentKind::Whiteboard;
        nb.pages = vec![Page::new_whiteboard(
            PaperTemplate::Dotted,
            PaperTheme::White,
        )];
        nb
    }

    pub fn new_text_document(title: impl Into<String>, folder_id: Option<Uuid>) -> Self {
        let mut nb = Self::new(
            title,
            folder_id,
            CoverStyle::Cream,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.kind = DocumentKind::TextDocument;
        {
            use crate::engine::richtext::*;
            let title = "Untitled Document";
            let body = "\n\nStart typing your notes here. Use the ribbon above for fonts, sizes, colours, lists and more.\n\n[ ] Try Bold with Ctrl+B\n[ ] Make a numbered list\n[ ] Export to Word (.docx) from the File tab";
            nb.flow_text = format!("{title}{body}");
            let n = char_len(&nb.flow_text);
            let mut attrs = vec![CharStyle::default(); n];
            modify_range(&mut attrs, 0, char_len(title), |c| {
                c.size_pt = 28;
                c.flags = BOLD;
                c.color = rgb_u32([31, 78, 140]);
            });
            nb.flow_attrs = encode_runs(&attrs);
        }
        nb
    }

    pub fn quick_scratchpad(folder_id: Option<Uuid>) -> Self {
        Self::new(
            "Untitled Notebook",
            folder_id,
            CoverStyle::Kraft,
            PaperSize::A4,
            PaperTemplate::RuledNarrow,
            PaperTheme::White,
        )
    }

    /// Apply a page reordering to hyperlink and outline destinations.
    pub fn remap_destinations(&mut self, map: impl Fn(usize) -> Option<usize>) {
        for page in &mut self.pages {
            if !page.pdf_links.is_empty() {
                for link in std::sync::Arc::make_mut(&mut page.pdf_links) {
                    link.target_page_index = link.target_page_index.and_then(&map);
                }
            }
        }
        fn remap(items: &mut Vec<OutlineItem>, map: &impl Fn(usize) -> Option<usize>) {
            let mut result = Vec::new();
            for mut item in std::mem::take(items) {
                remap(&mut item.children, map);
                if let Some(index) = map(item.page_index) {
                    item.page_index = index;
                    result.push(item);
                } else {
                    result.extend(item.children);
                }
            }
            *items = result;
        }
        remap(&mut self.outline, &map);
    }

    pub fn touch(&mut self) {
        self.modified_at = Utc::now();
        self.revision = self.revision.saturating_add(1);
    }
}

#[cfg(test)]
mod step2a_tests;
