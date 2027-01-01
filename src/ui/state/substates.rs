//! Focused domain sub-structs extracted from `NoteSysApp` to eliminate god-struct bloat
//! and unlock disjoint field borrows across UI panels.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;
use uuid::Uuid;

use super::types::{
    ExportRangeMode, ExportSheet, ImportSheet, InsertPosition, LibraryFilter, LibrarySection,
    LibrarySort, LockPrompt, NewNotebookModal, RightDrawer, SidebarTab,
};
use crate::model::ink::RgbaColor;

/// State for the floating translation panel & background translation worker.
pub struct TranslateState {
    pub open: bool,
    pub service: crate::engine::translate::TranslateService,
    pub from: crate::engine::translate::Lang,
    pub to: crate::engine::translate::Lang,
    pub source: String,
    pub output: String,
    pub error: Option<String>,
    pub detected_from: Option<crate::engine::translate::Lang>,
    pub pick_mode: bool,
}

impl TranslateState {
    pub fn new(wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>) -> Self {
        Self {
            open: false,
            service: crate::engine::translate::TranslateService::new(wake),
            from: crate::engine::translate::Lang::Auto,
            to: crate::engine::translate::Lang::English,
            source: String::new(),
            output: String::new(),
            error: None,
            detected_from: None,
            pick_mode: false,
        }
    }
}

/// State for the Signatures creation & insertion modal.
pub struct SignaturesState {
    pub open: bool,
    pub tab: u8,
    pub name: String,
    pub text: String,
    pub font: String,
    pub strokes: Vec<crate::model::ink::Stroke>,
}

impl Default for SignaturesState {
    fn default() -> Self {
        Self {
            open: false,
            tab: 0,
            name: crate::i18n::say("My Signature").to_string(),
            text: crate::i18n::say("NoteTypeSys User").to_string(),
            font: "Georgia".to_string(),
            strokes: Vec::new(),
        }
    }
}

/// State for the LaTeX equation editor and webcam capture modals.
pub struct MediaModalsState {
    pub latex_open: bool,
    pub latex_input: String,
    pub latex_error: Option<String>,
    pub editing_latex_image: Option<(usize, Uuid)>,
    pub webcam_open: bool,
    pub webcam_selected_idx: u32,
    pub webcam_error: Option<String>,
    pub webcam_cameras: Vec<crate::engine::webcam::CameraDevice>,
    pub webcam_cameras_loaded: bool,
}

impl Default for MediaModalsState {
    fn default() -> Self {
        Self {
            latex_open: false,
            latex_input: r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}".to_string(),
            latex_error: None,
            editing_latex_image: None,
            webcam_open: false,
            webcam_selected_idx: 0,
            webcam_error: None,
            webcam_cameras: Vec::new(),
            webcam_cameras_loaded: false,
        }
    }
}

/// State for measurement scale calibration modal & canvas point-picking mode.
pub struct CalibrationModalState {
    pub open: bool,
    pub pick_mode: bool,
    pub points: Vec<(f32, f32)>,
    pub known_len: f64,
    pub unit: crate::model::measurements::LengthUnit,
}

impl Default for CalibrationModalState {
    fn default() -> Self {
        Self {
            open: false,
            pick_mode: false,
            points: Vec::new(),
            known_len: 10.0,
            unit: crate::model::measurements::LengthUnit::Meters,
        }
    }
}

/// State for the Document Builder (batch margins, watermarks, overlays, page assembly).
pub struct DocBuilderState {
    pub open: bool,
    pub selected: BTreeSet<usize>,
    pub margins: [f32; 4],
    pub margin_color: RgbaColor,
    pub wm_text: String,
    pub wm_size: f32,
    pub wm_rot: f32,
    pub wm_opacity: f32,
    pub wm_above: bool,
    pub wm_color: RgbaColor,
    pub overlay_layer: String,
}

impl Default for DocBuilderState {
    fn default() -> Self {
        Self {
            open: false,
            selected: BTreeSet::new(),
            margins: [10.0, 10.0, 10.0, 10.0],
            margin_color: RgbaColor::rgb(255, 255, 255),
            wm_text: "CONFIDENTIAL".to_string(),
            wm_size: 42.0,
            wm_rot: -35.0,
            wm_opacity: 0.18,
            wm_above: true,
            wm_color: RgbaColor::rgb(190, 30, 45),
            overlay_layer: crate::i18n::say("Overlay").to_string(),
        }
    }
}

/// State for PDF Operations (redaction, compression, and visual PDF comparison).
pub struct PdfOpsState {
    pub open: bool,
    pub redact_drag_start_mm: Option<(usize, (f32, f32))>,
    pub redact_draft_rect_mm: Option<(usize, [f32; 4])>,
    pub redact_fill_color: RgbaColor,
    pub redact_overlay_text: String,
    pub redact_search_query: String,
    pub compress_quality: crate::engine::pdf_io::PdfQuality,
    pub compress_report: Option<String>,
    pub diff_partner_name: String,
    pub diff_results: Vec<crate::engine::pdf_ops::PageDiff>,
    pub diff_selected_page: usize,
    pub diff_preview_tex: Option<egui::TextureHandle>,
    /// Words that differ, and the notebook the results are about.
    pub diff_changes: Vec<crate::engine::pdf_compare::TextChange>,
    pub diff_doc: Uuid,
    /// The comparison that is running, with the other document's title.
    pub diff_job: Option<
        std::sync::mpsc::Receiver<Result<(String, crate::engine::pdf_compare::Report), String>>,
    >,
    /// The change that was gone to: notebook, page and boxes to mark.
    pub diff_mark: Option<(Uuid, usize, Vec<[f32; 4]>)>,
}

impl Default for PdfOpsState {
    fn default() -> Self {
        Self {
            open: false,
            redact_drag_start_mm: None,
            redact_draft_rect_mm: None,
            redact_fill_color: RgbaColor::rgb(18, 18, 22),
            redact_overlay_text: String::new(),
            redact_search_query: String::new(),
            compress_quality: crate::engine::pdf_io::PdfQuality::Balanced,
            compress_report: None,
            diff_partner_name: String::new(),
            diff_results: Vec::new(),
            diff_selected_page: 0,
            diff_preview_tex: None,
            diff_changes: Vec::new(),
            diff_doc: Uuid::nil(),
            diff_job: None,
            diff_mark: None,
        }
    }
}

/// State for the Custom Paper Template editor & persistent template store.
pub struct CustomTemplateState {
    pub open: bool,
    pub store: crate::model::custom_templates::CustomTemplateStore,
    pub editing_id: Option<Uuid>,
    pub name: String,
    pub base: crate::model::document::PaperTemplate,
    pub size: crate::model::document::PaperSize,
    pub custom_w: f32,
    pub custom_h: f32,
    pub bg: RgbaColor,
    pub line: RgbaColor,
    pub line_spacing: f32,
}

impl CustomTemplateState {
    pub fn load() -> Self {
        Self {
            open: false,
            store: crate::model::custom_templates::CustomTemplateStore::load(),
            editing_id: None,
            name: crate::i18n::say("My Custom Paper").to_string(),
            base: crate::model::document::PaperTemplate::RuledMedium,
            size: crate::model::document::PaperSize::A4,
            custom_w: 210.0,
            custom_h: 297.0,
            bg: RgbaColor::rgb(255, 255, 255),
            line: RgbaColor::rgb(198, 212, 232),
            line_spacing: 7.0,
        }
    }
}

/// State for PDF/canvas markup inspector filtering, custom columns, and replies.
pub struct MarkupUiState {
    pub query: crate::engine::markup_io::MarkupQuery,
    pub custom_columns: Vec<String>,
    pub new_custom_col_name: String,
    pub reply_draft: String,
    pub note_draft: String,
    pub note_draft_for: Option<(usize, Uuid)>,
    pub selected_id: Option<(usize, Uuid)>,
    pub stamp_tag_filter: String,
    pub show_scan_review: bool,
    pub scan_edit_target: Option<(usize, usize)>,
    pub scan_edit_draft: String,
}

impl Default for MarkupUiState {
    fn default() -> Self {
        Self {
            query: crate::engine::markup_io::MarkupQuery::default(),
            custom_columns: vec![crate::i18n::say("Status").to_string()],
            new_custom_col_name: String::new(),
            reply_draft: String::new(),
            note_draft: String::new(),
            note_draft_for: None,
            selected_id: None,
            stamp_tag_filter: String::new(),
            show_scan_review: false,
            scan_edit_target: None,
            scan_edit_draft: String::new(),
        }
    }
}

/// Draft state for creating, re-editing, styling, or removing a PDF text replacement.
#[derive(Debug, Clone)]
pub struct OverrideDraft {
    pub page_index: usize,
    pub existing_id: Option<Uuid>,
    pub rect_mm: [f32; 4],
    pub original_text: String,
    pub replacement_text: String,
    pub font_size_pt: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: RgbaColor,
}

/// State for active PDF text selection, drag marquee, and inline text override editing.
#[derive(Default)]
pub struct TextSelectState {
    pub drag: Option<(usize, (f32, f32), (f32, f32))>,
    pub rect: Option<(usize, [f32; 4])>,
    pub selected_text: String,
    pub selected_quads: Vec<[f32; 4]>,
    pub editing_override: Option<OverrideDraft>,
    /// The box that was cut out of a page, with its panel.
    pub snip: Option<crate::ui::canvas::snip::Snip>,
}

/// State for active engineering/architectural measurement tools on the canvas.
pub struct MeasureUiState {
    pub active_kind: crate::model::measurements::MeasurementKind,
    pub depth_real: f64,
    pub draft_page: Option<usize>,
    pub draft_points: Vec<(f32, f32)>,
    pub active_count_id: Option<Uuid>,
}

impl Default for MeasureUiState {
    fn default() -> Self {
        Self {
            active_kind: crate::model::measurements::MeasurementKind::LinearLength,
            depth_real: 1.0,
            draft_page: None,
            draft_points: Vec::new(),
            active_count_id: None,
        }
    }
}

/// Messages at the bottom of the window.
#[derive(Default)]
pub struct ToastUiState {
    pub host: crate::ui::toast::ToastHost<super::Undo>,
    /// The latest message and when it was said.
    pub current: Option<(String, Instant)>,
    /// What Ctrl+Z takes back outside a document. It stays after its message is gone.
    pub last_undo: Option<super::Undo>,
}

impl ToastUiState {
    pub fn say(&mut self, msg: impl Into<String>, undo: Option<super::Undo>) {
        let msg: String = msg.into();
        let msg = crate::i18n::say(&msg).to_owned();
        self.last_undo = undo.or(self.last_undo);
        self.host.push(
            super::toast_kind(&msg),
            msg.clone(),
            undo.map(|u| (crate::i18n::say("Undo"), u)),
        );
        self.current = Some((msg, Instant::now()));
    }
}

/// State for active vector shape styling (dash, hatch, arrows, opacity) and Format Painter.
pub struct ShapeStyleState {
    pub dash: crate::model::ink::DashStyle,
    pub hatch: crate::model::ink::HatchPattern,
    pub start_arrow: crate::model::ink::ArrowHead,
    pub end_arrow: crate::model::ink::ArrowHead,
    pub opacity: f32,
    pub format_painter: Option<super::FormatPainterStyle>,
}

impl Default for ShapeStyleState {
    fn default() -> Self {
        Self {
            dash: crate::model::ink::DashStyle::Solid,
            hatch: crate::model::ink::HatchPattern::None,
            start_arrow: crate::model::ink::ArrowHead::None,
            end_arrow: crate::model::ink::ArrowHead::None,
            opacity: 1.0,
            format_painter: None,
        }
    }
}

/// Workspace split-view, sidebar, right-drawer, and presentation chrome state.
pub struct WorkspaceSplitState {
    pub split_view: bool,
    pub split_tab: Option<usize>,
    pub split_ratio: f32,
    pub split_vertical: bool,
    pub split_sync_scroll: bool,
    pub split_focus_secondary: bool,
    pub sidebar_open: bool,
    pub sidebar_right: bool,
    /// Content Manager filter: `0 = All Pages`, `1 = Bookmarks`, `2 = Annotated Pages`.
    pub sidebar_page_filter: u8,
    pub sidebar_tab: SidebarTab,
    pub right_drawer: RightDrawer,
    pub drawer_content: RightDrawer,
    pub presentation_mode: bool,
    /// Presentation mirror mode: `0 = Mirror Full Page`, `1 = Mirror Presenter Page`, `2 = Mirror Entire Screen`.
    pub presentation_style: u8,
    /// Hidden private presenter notes visible only on the main screen during Presentation Mode.
    pub presenter_notes: String,
    /// Optional notebook tab popped out into a secondary native OS window (multi-monitor).
    pub popout_tab: Option<usize>,
    /// Independent page index shown in the popped-out secondary window.
    pub popout_page: usize,
    /// Zoom multiplier for the popped-out secondary window.
    pub popout_zoom: f32,
}

impl Default for WorkspaceSplitState {
    fn default() -> Self {
        Self {
            split_view: false,
            split_tab: None,
            split_ratio: 0.5,
            split_vertical: false,
            split_sync_scroll: false,
            split_focus_secondary: false,
            sidebar_open: false,
            sidebar_right: false,
            sidebar_page_filter: 0,
            sidebar_tab: SidebarTab::Thumbnails,
            right_drawer: RightDrawer::None,
            drawer_content: RightDrawer::None,
            presentation_mode: false,
            presentation_style: 0,
            presenter_notes: String::new(),
            popout_tab: None,
            popout_page: 0,
            popout_zoom: 1.0,
        }
    }
}

/// Right-drawer interactive state (Add Page position, Export range, Go-to-Page, Dictionary lookup).
pub struct DrawerToolsState {
    pub add_page_position: InsertPosition,
    pub export_range_mode: ExportRangeMode,
    pub export_range_text: String,
    pub goto_page_text: String,
    pub goto_preview: Option<usize>,
    pub goto_dialog_open: bool,
    pub dict_lookup_open: bool,
    pub dict_lookup_query: String,
}

impl Default for DrawerToolsState {
    fn default() -> Self {
        Self {
            add_page_position: InsertPosition::After,
            export_range_mode: ExportRangeMode::AllPages,
            export_range_text: "1-1".into(),
            goto_page_text: "1".into(),
            goto_preview: None,
            goto_dialog_open: false,
            dict_lookup_open: false,
            dict_lookup_query: String::new(),
        }
    }
}

/// Library browsing, search, sorting, folder creation/move/rename, and trash check state.
pub struct LibraryUiState {
    pub sidebar_open: bool,
    pub section: LibrarySection,
    pub current_folder_id: Option<Uuid>,
    pub grid_view: bool,
    pub sort: LibrarySort,
    pub filter: LibraryFilter,
    pub search: String,
    pub move_target: Option<(Uuid, Option<Uuid>)>,
    pub rename_target: Option<(Uuid, bool, String)>,
    pub new_folder_dialog_open: bool,
    pub new_folder_name: String,
    pub new_folder_color: [u8; 3],
    pub new_workspace_name: String,
    pub stress: bool,
    pub trash_checked: Option<Instant>,
    pub watched_scanned: bool,
    pub pick: crate::ui::library_pick::Pick,
}

impl Default for LibraryUiState {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            section: LibrarySection::Documents,
            current_folder_id: None,
            grid_view: true,
            sort: LibrarySort::Date,
            filter: LibraryFilter::All,
            search: String::new(),
            move_target: None,
            rename_target: None,
            new_folder_dialog_open: false,
            new_folder_name: String::new(),
            new_folder_color: [56, 182, 230],
            new_workspace_name: String::new(),
            stress: false,
            trash_checked: None,
            watched_scanned: false,
            pick: Default::default(),
        }
    }
}

/// Centralized modal/sheet visibility flags for Settings, Add Page, Import/Export, Lock, & New Notebook.
#[derive(Default)]
pub struct OverlayUiState {
    pub settings_open: bool,
    pub settings_page: crate::ui::settings::SettingsPage,
    pub add_page_open: bool,
    pub toolbar_customize_open: bool,
    pub page_setup_open: bool,
    pub word_lock: Option<crate::ui::word_lock::Ask>,
    pub import_sheet: Option<ImportSheet>,
    pub export_sheet: Option<ExportSheet>,
    pub export_after_open: Option<Uuid>,
    pub lock_prompt: Option<LockPrompt>,
    pub new_notebook_modal: NewNotebookModal,
}

/// Text recognition: background coordinator, memory budget, download channel, and manual OCR queue.
pub struct OcrUiState {
    pub coordinator: crate::ocr::OcrCoordinator,
    pub budget_mb: usize,
    pub last_markdown: Option<(Uuid, Uuid, String)>,
    pub download_rx: Option<mpsc::Receiver<Result<String, String>>>,
    pub manual_queue: VecDeque<(Uuid, usize)>,
}

impl OcrUiState {
    pub fn new(wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>) -> Self {
        Self {
            coordinator: crate::ocr::OcrCoordinator::new(wake),
            budget_mb: 560,
            last_markdown: None,
            download_rx: None,
            manual_queue: VecDeque::new(),
        }
    }
}

/// Notebook opening, file-drop PDF import queue, and GoodNotes/batch migration state.
pub struct ImportUiState {
    pub notebook_opener: crate::ui::notebook_open::NotebookOpener,
    pub migration_rx: Option<
        mpsc::Receiver<(
            crate::migrate::Report,
            Vec<crate::model::library::NotebookMeta>,
        )>,
    >,
    /// Files converted so far, and how many there are.
    pub migration_progress: Option<std::sync::mpsc::Receiver<(usize, usize)>>,
    pub pdf_drop: Option<mpsc::Receiver<crate::ui::transfer::PdfImportUpdate>>,
    pub pdf_password: Option<crate::ui::transfer::PdfImportPassword>,
    pub pending_pdf_imports: VecDeque<PathBuf>,
    pub migration_report: Option<crate::migrate::Report>,
    pub drop_hover: Vec<String>,
}

/// Background print temp-files, active export worker, and scheduled local backup state.
pub struct ExportBackupState {
    pub print_files: Vec<tempfile::NamedTempFile>,
    pub export_worker: Option<std::thread::JoinHandle<super::ExportOutcome>>,
    pub backup_folder: Option<PathBuf>,
    pub backup_worker: Option<std::thread::JoinHandle<Result<(), String>>>,
    pub backup_due: Option<Instant>,
}

/// Native stylus pipeline, per-frame pen packets, momentary shortcuts, radial palette, & calibration.
pub struct PenInputState {
    pub session: crate::engine::pen::PenSession,
    pub installed: bool,
    pub points: Vec<crate::engine::pen::PenPoint>,
    pub momentary: Vec<crate::ui::pen_actions::Momentary>,
    pub radial: Option<crate::ui::radial::RadialState>,
    pub calib: crate::ui::calibration::CalibrationState,
    pub dev_sim_t: Option<f64>,
}

/// Inline handwriting math watch/solver state.
pub struct MathUiState {
    pub watch: HashMap<Uuid, (usize, Option<Uuid>)>,
    pub pending: Option<(Uuid, Uuid, Uuid, f64)>,
    pub teach: Option<Uuid>,
    pub input: String,
    pub result: Option<crate::engine::intelligence::MathSolution>,
}

impl Default for MathUiState {
    fn default() -> Self {
        Self {
            watch: HashMap::new(),
            pending: None,
            teach: None,
            input: "2x + 5 = 17".into(),
            result: None,
        }
    }
}

/// Local account, onboarding flow, interactive tour, and avatar texture state.
pub struct AccountUiState {
    pub account: Option<crate::model::account::Account>,
    /// The first minute with the app, while it runs.
    pub welcome: Option<crate::ui::welcome::Welcome>,
    pub tour: Option<crate::ui::onboarding::Tour>,
    pub avatar_tex: Option<egui::TextureHandle>,
    pub avatar_checked: bool,
    pub sheet_name: String,
}

impl AccountUiState {
    pub fn load() -> Self {
        Self {
            account: crate::model::account::Account::load(),
            welcome: None,
            tour: None,
            avatar_tex: None,
            avatar_checked: false,
            sheet_name: String::new(),
        }
    }
}
