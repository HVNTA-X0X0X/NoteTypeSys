//! Modular application state for NoteTypeSys.
//!
//! Split by responsibility to eliminate monolithic coupling while keeping every
//! `crate::ui::state::*` symbol re-exported at the module root:
//! - [`types`]: screens, enums, sheets, modals, and range parsing
//! - [`tool_config`]: tool presets, zoom window, and precision instruments
//! - [`open_document`]: per-tab document state and texture caches
//! - [`io_lifecycle`]: persistence, debounced background saves, cache trim, and progressive open
//! - [`ocr_stt_knowledge`]: local OCR, dictation, translate, Knowledge sync, and auto-lock
//! - [`export_insert`]: creation, media/clipboard insertion, tabs, export, printing, and backup

mod export_insert;
pub use export_insert::clipboard_png;
mod io_lifecycle;
mod ocr_stt_knowledge;
mod open_document;
mod substates;
mod tool_config;
mod types;

pub use open_document::OpenDocument;
#[allow(unused_imports)]
pub use substates::{
    AccountUiState, CalibrationModalState, CustomTemplateState, DocBuilderState, DrawerToolsState,
    ExportBackupState, ImportUiState, LibraryUiState, MarkupUiState, MathUiState, MeasureUiState,
    MediaModalsState, OcrUiState, OverlayUiState, OverrideDraft, PdfOpsState, PenInputState,
    ShapeStyleState, SignaturesState, TextSelectState, ToastUiState, TranslateState,
    WorkspaceSplitState,
};
pub use tool_config::{
    ActiveStrokeCapture, LaserPoint, ProtractorState, RulerState, SplineDraft, ToolConfig,
    ZoomWindowState,
};
pub use types::{
    ActiveTool, AppScreen, BrushChoice, DEFAULT_TOOLBAR_ORDER, ExportRangeMode, ExportSheet,
    ImportSheet, InsertPosition, LaserMode, LibraryFilter, LibrarySection, LibrarySort, LockMode,
    LockPrompt, NewNotebookModal, PenCursorStyle, QuizQuestion, RightDrawer, SaveStatus,
    SidebarTab, StudySessionState, TOOLBAR_ITEMS, Undo, normalize_toolbar_order, parse_page_range,
};

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::sync::mpsc;
use std::time::Instant;

use uuid::Uuid;

use crate::engine::audio::AudioEngine;
use crate::engine::intelligence::MindMapNode;
use crate::engine::lasso::LassoClipboard;
pub use crate::model::ink::RgbaColor;
use crate::model::library::LibraryIndex;

/// Top-level native application state.
type RecognitionRx = (
    Uuid,
    Uuid,
    u64,
    std::sync::mpsc::Receiver<Result<Vec<crate::model::ink::RecognizedInkSpan>, String>>,
);
pub type FormatPainterStyle = (
    RgbaColor,
    Option<RgbaColor>,
    f32,
    crate::model::ink::DashStyle,
    crate::model::ink::HatchPattern,
    crate::model::ink::ArrowHead,
    crate::model::ink::ArrowHead,
    f32,
);

pub struct NoteSysApp {
    /// Print temp files, active background export worker, and scheduled backup state.
    pub export_backup: ExportBackupState,
    pub screen: AppScreen,
    /// This tab closes at the start of the next frame.
    pub closing_tab: Option<Uuid>,
    pub library: LibraryIndex,

    // Library browsing & modal overlay state
    pub library_ui: LibraryUiState,
    pub overlays_ui: OverlayUiState,
    pub os_dark: bool,
    pub os_accent_cached: Option<[u8; 3]>,
    pub theme_applied_for: bool,
    pub lib_thumbs: HashMap<Uuid, (i64, Option<egui::TextureHandle>)>,
    thumb_pending: HashSet<(Uuid, i64)>,
    thumb_req_tx: Option<mpsc::Sender<(Uuid, i64, egui::Context)>>,
    thumb_res_rx: mpsc::Receiver<(Uuid, i64, Option<egui::ColorImage>)>,
    thumb_res_tx: mpsc::Sender<(Uuid, i64, Option<egui::ColorImage>)>,
    /// Local account, onboarding, tour, and avatar state.
    pub account_ui: AccountUiState,
    pub started: std::time::Instant,
    pub shown_window: bool,
    /// Where the window was, to open it there again.
    pub window_memory: crate::ui::window_memory::WindowMemory,
    /// The primary window handles launch requests forwarded by other processes.
    pub receives_launch_requests: bool,
    /// Rendered copies of the ink on dense pages (see `canvas::ink_layer`).
    pub ink_cache: super::canvas::InkCache,
    /// Writes notebooks and the library index on background threads.
    pub saver: crate::model::saver::Saver,
    /// Text recognition: background coordinator, memory budget, and batch OCR queue.
    pub ocr_ui: OcrUiState,
    /// Accessible Translate service & sheet state.
    pub translate_ui: TranslateState,
    /// How long recent background saves took on the saver thread (newest last), for diagnostics.
    pub save_log: Vec<std::time::Duration>,
    /// A notebook that is being opened, and the words to go to in it.
    pub find_on_open: Option<(uuid::Uuid, String)>,
    /// The notebook the user saved by hand and has not been told about yet.
    pub tell_saved: Option<uuid::Uuid>,
    pub files: super::files::Files,
    pub copies: super::copies::Copies,
    pub library_writer: crate::model::saver::LibraryWriter,
    /// Where each page was drawn last frame (screen points) and the scale used; read by tests.
    pub last_page_rects: Vec<(usize, egui::Rect)>,
    pub last_px_per_mm: f32,
    /// Inline Math Assist state.
    pub math_ui: MathUiState,
    pub wide_glyphs_dirty: bool,
    pub master: crate::model::masterlock::MasterLock,
    pub auto_lock: crate::model::masterlock::AutoLock,

    // Workspace tabs & split-view
    pub open_docs: Vec<OpenDocument>,
    pub active_tab: usize,
    pub split_ui: WorkspaceSplitState,

    // Tools & input state
    pub tools: ToolConfig,
    pub keys: crate::model::keybindings::KeybindingMap,
    pub active_capture: Option<ActiveStrokeCapture>,
    pub zoom_window: ZoomWindowState,
    pub ruler: RulerState,
    pub laser_trail: Vec<LaserPoint>,
    /// Raw pen / touch / mouse tracker and this frame's resolved output.
    pub input: crate::engine::input::InputTracker,
    pub frame_input: crate::engine::input::FrameOutput,
    pub eraser_scratch: crate::engine::eraser::EraserScratch,
    pub input_last_pos: Option<egui::Pos2>,
    pub text_sessions: HashMap<Uuid, super::text_editor::EditorSession>,
    pub font_book: super::text_editor::FontBook,
    pub capture_t0: f64,
    pub clipboard: LassoClipboard,
    pub copied_page: Option<tempfile::NamedTempFile>,
    pub active_element_id: Option<Uuid>,
    pub new_element_name: String,
    pub new_element_collection: String,

    // Right drawer interactive state
    pub drawer_tools: DrawerToolsState,
    /// Backdrop and appearance last handed to the compositor, so it is only asked on change.
    pub window_chrome_dark: Option<(bool, bool)>,
    /// Native stylus pipeline, frame points, momentary actions, radial palette, & calibration.
    pub pen_input: PenInputState,
    pub new_outline_title: String,
    pub recognition: Option<RecognitionRx>,
    pub demo: Option<crate::demo::Demo>,
    pub mind_map: Option<MindMapNode>,
    pub text_summary_output: String,

    // Audio-synced ink engine & Handy-optimized Speech-to-Text Dictation
    pub audio: AudioEngine,
    pub stt: crate::engine::stt::SttEngine,
    pub dictation: super::dictation::DictationUi,
    pub school: super::school::SchoolPage,
    pub organize: super::organize::Organize,
    pub style_watch: super::knowledge_style::Watch,
    /// Tabs that were closed, the last one at the end, with their page.
    pub closed_tabs: Vec<(Uuid, usize)>,
    pub vim: super::vim::Vim,
    pub typing: super::typing::Order,
    /// When the companion was last told what is coming.
    pub reminders_left: Option<std::time::Instant>,
    pub study_tools: super::study_tools::StudyTools,
    pub study_import: super::study_import::StudyImport,
    pub picture_cards: super::picture_cards::PictureCards,
    pub recording_edit: super::recording_edit::RecordingEdit,
    pub recording_doc: Option<Uuid>,

    // Study / Flashcards
    pub study: StudySessionState,
    pub filee: super::filee::Filee,
    pub links: super::links::Links,
    pub database_ui: super::database::DatabaseUiState,
    pub compass: super::canvas::instruments::CompassState,
    pub set_square: super::canvas::instruments::SetSquareState,
    pub blocks_open: bool,
    pub knowledge_index: crate::engine::knowledge::KnowledgeIndex,
    pub notesy: super::notesy::NotesyCompanion,
    pub resume: super::resume::Resume,
    pub tips: super::tips::Tips,
    pub molecules: super::molecule::Molecules,
    pub cutout_job: Option<super::cutout::Job>,

    // Toast notification banner & stacked Sileo ToastHost queue
    pub toast_ui: ToastUiState,

    // Pending actions (e.g. from toolbar -> canvas)
    pub pending_save_as_element: bool,
    pub comment_draft: String,

    // Step 2B: Dual pens, rich shape styling, format painter, Dial, LaTeX, Signatures, Webcam, Cropper, Markups, Text Select, Hyperlinks
    pub pen_slots: [crate::model::settings::PenSlotPreset; 2],
    pub active_pen_slot: usize,
    pub shape_style: ShapeStyleState,
    pub dial: crate::engine::dial::DialController,
    pub signature_library: crate::model::signatures::SignatureLibrary,
    pub cloud: crate::cloud::manager::CloudManager,
    pub cloud_ui: super::cloud_page::CloudUi,
    pub live: super::live::Live,
    pub calculator: super::calculator::Calculator,
    pub task_store: crate::model::tasks::TaskStore,
    /// Cloud auto-save: the debounce queue and what the status line says.
    pub autosync: crate::cloud::autosync::AutoSync,
    pub autosync_batch: Vec<Uuid>,
    pub autosync_last_error: Option<String>,
    /// Notebook opening, PDF drop queue, and batch migration state.
    pub import_ui: ImportUiState,
    pub signatures_ui: SignaturesState,
    pub media_modals: MediaModalsState,
    pub crop_image_target: Option<(usize, Uuid, [f32; 4])>,
    pub pending_external_url: Option<String>,
    pub hyperlink_draft: Option<(usize, [f32; 4], u8, String, String)>,
    pub markup_ui: MarkupUiState,
    pub text_select: TextSelectState,
    /// Standalone Knowledge workspace — completely severed from NoteTypeSys Documents.
    pub knowledge_space: crate::engine::knowledge_standalone::KnowledgeSpace,
    pub web_clip: Option<crate::ui::web_clip::WebClip>,
    /// Keeps Knowledge in step with a folder of Markdown files.
    pub knowledge_folder: crate::engine::knowledge_folder::Folder,
    pub snap: crate::engine::snap::SnapConfig,
    pub last_snap: Option<crate::engine::snap::SnapResult>,
    pub protractor: ProtractorState,
    pub protractor_drag_mode: u8,
    pub measure_ui: MeasureUiState,
    pub calibration_ui: CalibrationModalState,
    pub new_viewport_name: String,
    pub new_layer_name: String,
    pub layer_rename_target: Option<(Uuid, String)>,
    pub doc_builder: DocBuilderState,
    pub pdf_ops: PdfOpsState,
    pub custom_tpl: CustomTemplateState,
}

/// Autosave waits for this much quiet after the last edit (a debounce), so ink is saved a moment
/// after the pen lifts instead of on a timer.
pub const SAVE_QUIET: std::time::Duration = std::time::Duration::from_secs(1);
/// ... but never longer than this from the first unsaved change, however busy the writing.
pub const SAVE_LONGEST: std::time::Duration = std::time::Duration::from_secs(10);
/// How long to wait before trying again after a save that failed.
pub const SAVE_RETRY: std::time::Duration = std::time::Duration::from_secs(30);

/// Result of a background export: the toast to show plus, for printing, the temp PDF the print
/// handler still reads; `Err` carries the complete error toast.
pub type ExportOutcome = Result<(String, Option<tempfile::NamedTempFile>), String>;

impl NoteSysApp {
    /// Apply a side-button event from the pen. `fallback` is where the radial palette opens when
    /// the pen position is unknown.
    pub fn apply_barrel_event(
        &mut self,
        ev: crate::engine::pen::BarrelEvent,
        fallback: egui::Pos2,
    ) {
        use super::pen_actions::{Fired, begin, end, fire};
        use crate::engine::pen::BarrelEvent::*;
        match ev {
            Begin(a) => begin(&mut self.tools, &mut self.pen_input.momentary, a),
            End(a) => {
                // Smart Lasso: letting go of the button must not throw the selection away. While a
                // selection (or a loop still being drawn) exists the Lasso tool stays active so it
                // can be moved, resized and shown with its frame; any other tool choice ends it.
                let keep_lasso = a == crate::engine::pen::PenAction::SmartLasso
                    && self
                        .active_doc()
                        .is_some_and(|d| !d.lasso.is_empty() || !d.lasso_polygon.is_empty());
                if keep_lasso {
                    if let Some(i) = self.pen_input.momentary.iter().rposition(|m| m.action == a) {
                        self.pen_input.momentary.remove(i);
                    }
                    self.tools.lasso_return = Some(self.tools.previous_pen_tool);
                    self.tools.active_tool = ActiveTool::Lasso;
                } else {
                    end(&mut self.tools, &mut self.pen_input.momentary, a)
                }
            }
            Fire(a) => match fire(&mut self.tools, a) {
                Fired::OpenRadial => {
                    // Pressing the same button again closes it.
                    self.pen_input.radial = match self.pen_input.radial {
                        Some(_) => None,
                        None => Some(super::radial::RadialState {
                            center: self.pen_input.session.pos.unwrap_or(fallback),
                        }),
                    };
                }
                Fired::Undo => super::toolbar_view::perform_undo(self),
                Fired::Nothing => {}
            },
        }
    }

    /// The preferences that persist across launches.
    pub fn prefs(&self) -> crate::prefs::Prefs {
        crate::prefs::Prefs {
            backup_folder: self.export_backup.backup_folder.clone(),
            theme_mode: self.tools.theme_mode,
            welcomed: self.tools.welcomed,
            typing_dust: self.tools.typing_dust,
            vim_keys: self.tools.vim_keys,
            reduce_motion: Some(self.tools.reduce_motion),
            low_power: Some(self.tools.low_power),
            ui_scale: self.tools.ui_scale,
            backdrop: self.tools.backdrop,
            mica_tint: self.tools.mica_tint,
            pen: self.pen_input.session.cfg,
            pressure_curve: self.tools.pressure_curve,
            pressure_bezier: self.tools.pressure_bezier,
            pressure_enabled: self.tools.pressure_enabled,
            tilt_sensitivity: self.tools.tilt_sensitivity,
            accent_color: self.tools.accent_color,
            vibrancy: self.tools.vibrancy,
            ui_font: self.tools.ui_font.clone(),
            app_language: self.tools.app_language.clone(),
            recognition_language: self.tools.recognition_language.clone(),
            writing_feel: self.tools.writing_feel,
            index_handwriting: self.tools.index_handwriting,
            update_by_itself: self.tools.update_by_itself,
            compact_lzx_saves: crate::model::nsn::default_compact_lzx(),
            start_with: self.tools.start_with,
            date_style: self.tools.date_style,
            time_style: self.tools.time_style,
            pull_to_add_page: self.tools.pull_to_add_page,
            show_hover_preview: self.tools.show_hover_preview,
            default_scroll_horizontal: self.tools.default_scroll_horizontal,
            zoom_auto_advance: self.tools.zoom_auto_advance,
            auto_open_imported: self.tools.auto_open_imported,
            open_docs_as_tabs: self.tools.open_docs_as_tabs,
            page_color_mode: self.tools.page_color_mode,
            toolbar_order: self.tools.toolbar_order.clone(),
            toolbar_hidden: self.tools.toolbar_hidden.clone(),
            last_viewed_pages: self.import_ui.notebook_opener.export_persisted_pages(),
            resume: super::resume::Resume {
                pens: Some(super::resume::Pens::of(&self.tools)),
                ..self.resume.clone()
            },
            told: self.tips.told.clone(),
        }
        .clamped()
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_context(&cc.egui_ctx, cc.storage)
    }

    /// The same app on a bare egui context (no window), for the benchmarks and tests.
    pub fn with_context(ctx: &egui::Context, storage: Option<&dyn eframe::Storage>) -> Self {
        // Notebooks saved by older versions are converted to .notesysnote asynchronously so startup never stalls.
        #[cfg(test)]
        let _ = crate::model::archive::migrate_legacy_notebooks();
        #[cfg(not(test))]
        let _ = std::thread::Builder::new()
            .name("notesys-legacy-migrate".into())
            .stack_size(4 * 1024 * 1024)
            .spawn(|| {
                let _ = crate::model::archive::migrate_legacy_notebooks();
            });
        #[cfg(test)]
        crate::model::brushes::load_library();
        #[cfg(not(test))]
        crate::engine::job_pool::JobPool::global().spawn_background(|| {
            crate::model::brushes::load_library();
        });
        super::theme::apply_theme(ctx);
        crate::engine::asyncload::Loader::global().set_wake(Box::new({
            let c = ctx.clone();
            move || c.request_repaint()
        }));
        let prefs = crate::prefs::Prefs::load(storage);
        // Only when something was stored: tests share the choice with each other.
        if storage.is_some() {
            crate::i18n::when::choose(prefs.date_style, prefs.time_style);
        }
        let library = crate::model::archive::load_library_index();
        let (thumb_res_tx, thumb_res_rx) = mpsc::channel();
        Self {
            export_backup: ExportBackupState {
                print_files: Vec::new(),
                export_worker: None,
                backup_folder: prefs.backup_folder.clone(),
                backup_worker: None,
                backup_due: prefs.backup_folder.as_ref().map(|_| Instant::now()),
            },
            screen: AppScreen::Library,
            closing_tab: None,
            library,
            library_ui: LibraryUiState::default(),
            overlays_ui: OverlayUiState::default(),
            os_dark: false,
            os_accent_cached: super::theme::os_accent(),
            theme_applied_for: false,
            lib_thumbs: HashMap::default(),
            thumb_pending: HashSet::default(),
            thumb_req_tx: None,
            thumb_res_rx,
            thumb_res_tx,
            account_ui: AccountUiState::load(),
            started: std::time::Instant::now(),
            shown_window: false,
            window_memory: Default::default(),
            receives_launch_requests: false,
            ink_cache: super::canvas::InkCache::new(ctx),
            save_log: Vec::new(),
            tell_saved: None,
            find_on_open: None,
            saver: crate::model::saver::Saver::new(Some(Box::new({
                let c = ctx.clone();
                move || c.request_repaint()
            }))),
            library_writer: crate::model::saver::LibraryWriter::new(),
            ocr_ui: OcrUiState::new(Some(std::sync::Arc::new({
                let c = ctx.clone();
                move || c.request_repaint()
            }))),
            translate_ui: TranslateState::new(Some(std::sync::Arc::new({
                let c = ctx.clone();
                move || c.request_repaint()
            }))),
            last_page_rects: Vec::new(),
            last_px_per_mm: 1.0,
            math_ui: MathUiState::default(),
            wide_glyphs_dirty: true,
            master: crate::model::masterlock::MasterLock::load(),
            auto_lock: Default::default(),
            open_docs: Vec::new(),
            active_tab: 0,
            split_ui: WorkspaceSplitState::default(),
            keys: crate::model::keybindings::KeybindingMap::load(),
            tools: {
                let mut d = ToolConfig::default();
                if let Some(pens) = &prefs.resume.pens {
                    pens.give(&mut d);
                }
                ToolConfig {
                    theme_mode: prefs.theme_mode,
                    welcomed: prefs.welcomed,
                    typing_dust: prefs.typing_dust,
                    vim_keys: prefs.vim_keys,
                    reduce_motion: prefs.reduce_motion.unwrap_or(d.reduce_motion),
                    low_power: prefs.low_power.unwrap_or(d.low_power),
                    ui_scale: prefs.ui_scale,
                    backdrop: prefs.backdrop,
                    mica_tint: prefs.mica_tint,
                    pressure_curve: prefs.pressure_curve,
                    pressure_bezier: prefs.pressure_bezier,
                    pressure_enabled: prefs.pressure_enabled,
                    tilt_sensitivity: prefs.tilt_sensitivity,
                    accent_color: prefs.accent_color,
                    vibrancy: prefs.vibrancy,
                    ui_font: prefs.ui_font.clone(),
                    app_language: prefs.app_language.clone(),
                    recognition_language: prefs.recognition_language.clone(),
                    writing_feel: prefs.writing_feel,
                    index_handwriting: prefs.index_handwriting,
                    update_by_itself: prefs.update_by_itself,
                    start_with: prefs.start_with,
                    date_style: prefs.date_style,
                    time_style: prefs.time_style,
                    pull_to_add_page: prefs.pull_to_add_page,
                    show_hover_preview: prefs.show_hover_preview,
                    default_scroll_horizontal: prefs.default_scroll_horizontal,
                    zoom_auto_advance: prefs.zoom_auto_advance,
                    auto_open_imported: prefs.auto_open_imported,
                    open_docs_as_tabs: prefs.open_docs_as_tabs,
                    page_color_mode: prefs.page_color_mode,
                    toolbar_order: prefs.toolbar_order.clone(),
                    toolbar_hidden: prefs.toolbar_hidden.clone(),
                    ..d
                }
            },
            active_capture: None,
            zoom_window: ZoomWindowState::default(),
            ruler: RulerState::default(),
            laser_trail: Vec::new(),
            input: Default::default(),
            frame_input: Default::default(),
            eraser_scratch: Default::default(),
            input_last_pos: None,
            text_sessions: HashMap::default(),
            font_book: Default::default(),
            capture_t0: 0.0,
            clipboard: LassoClipboard::default(),
            copied_page: None,
            active_element_id: None,
            new_element_name: crate::i18n::say("My Sticker").into(),
            new_element_collection: crate::i18n::say("Custom").into(),
            drawer_tools: DrawerToolsState::default(),
            window_chrome_dark: None,
            pen_input: PenInputState {
                session: crate::engine::pen::PenSession::new(
                    prefs.pen,
                    crate::engine::pen::PressureResponse {
                        curve: prefs.pressure_curve,
                        bezier: prefs.pressure_bezier,
                        enabled: prefs.pressure_enabled,
                    },
                ),
                installed: false,
                points: Vec::new(),
                momentary: Vec::new(),
                radial: None,
                calib: Default::default(),
                dev_sim_t: None,
            },
            new_outline_title: String::new(),
            recognition: None,
            demo: None,
            mind_map: None,
            text_summary_output: String::new(),
            recording_doc: None,
            audio: AudioEngine::default(),
            stt: crate::engine::stt::SttEngine::new(Some(std::sync::Arc::new({
                let c = ctx.clone();
                move || c.request_repaint()
            }))),
            dictation: Default::default(),
            files: Default::default(),
            copies: Default::default(),
            school: Default::default(),
            organize: Default::default(),
            style_watch: Default::default(),
            closed_tabs: Vec::new(),
            vim: Default::default(),
            typing: Default::default(),
            reminders_left: None,
            study_tools: Default::default(),
            study_import: Default::default(),
            picture_cards: Default::default(),
            recording_edit: Default::default(),
            study: StudySessionState::default(),
            filee: Default::default(),
            links: Default::default(),
            database_ui: Default::default(),
            compass: Default::default(),
            set_square: Default::default(),
            blocks_open: false,
            knowledge_index: crate::engine::knowledge::KnowledgeIndex::default(),
            notesy: Default::default(),
            resume: prefs.resume.clone(),
            tips: super::tips::Tips::new(prefs.told.clone()),
            molecules: Default::default(),
            cutout_job: None,
            toast_ui: ToastUiState::default(),
            pending_save_as_element: false,
            comment_draft: String::new(),
            pen_slots: [
                crate::model::settings::PenSlotPreset::default(),
                crate::model::settings::PenSlotPreset {
                    tool: crate::model::ink::PenTool::BallpointPen,
                    color: RgbaColor::rgb(30, 125, 245),
                    width_mm: 0.9,
                    grade: crate::engine::graphite::PencilGrade::Hb,
                },
            ],
            active_pen_slot: 0,
            shape_style: ShapeStyleState::default(),
            dial: crate::engine::dial::DialController::new(),
            signature_library: crate::model::signatures::SignatureLibrary::load(),
            live: Default::default(),
            calculator: Default::default(),
            cloud: crate::cloud::manager::CloudManager::new(&crate::cloud::cloud_dir()),
            cloud_ui: Default::default(),
            task_store: {
                crate::cloud::tasks_seal::install();
                crate::model::tasks::TaskStore::load()
            },
            autosync: Default::default(),
            autosync_batch: Vec::new(),
            autosync_last_error: None,
            import_ui: ImportUiState {
                notebook_opener: {
                    let mut opener = super::notebook_open::NotebookOpener::default();
                    opener.load_persisted_pages(&prefs.last_viewed_pages);
                    opener
                },
                migration_rx: None,
                migration_progress: None,
                pdf_drop: None,
                pdf_password: None,
                pending_pdf_imports: std::collections::VecDeque::new(),
                migration_report: None,
                drop_hover: Vec::new(),
            },
            signatures_ui: SignaturesState::default(),
            media_modals: MediaModalsState::default(),
            crop_image_target: None,
            pending_external_url: None,
            hyperlink_draft: None,
            markup_ui: MarkupUiState::default(),
            text_select: TextSelectState::default(),
            knowledge_space: crate::engine::knowledge_standalone::KnowledgeSpace::load_or_default(),
            web_clip: None,
            knowledge_folder: {
                let ctx = ctx.clone();
                crate::engine::knowledge_folder::Folder::load(move || ctx.request_repaint())
            },
            snap: crate::engine::snap::SnapConfig::default(),
            last_snap: None,
            protractor: ProtractorState::default(),
            protractor_drag_mode: 0,
            measure_ui: MeasureUiState::default(),
            calibration_ui: CalibrationModalState::default(),
            new_viewport_name: String::new(),
            new_layer_name: String::new(),
            layer_rename_target: None,
            doc_builder: DocBuilderState::default(),
            pdf_ops: PdfOpsState::default(),
            custom_tpl: CustomTemplateState::load(),
        }
    }

    pub fn recognize_page(&mut self, ctx: egui::Context) {
        if self.recognition.is_some() {
            return;
        }
        let Some(doc) = self.active_doc() else { return };
        let Some(page) = doc.notebook.pages.get(doc.active_page) else {
            return;
        };
        let ink = page.strokes.clone();
        let lang = self.tools.recognition_language.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.recognition = Some((doc.notebook.id, page.id, doc.notebook.revision, rx));
        std::thread::spawn(move || {
            let _ = tx.send(crate::engine::recognition::recognize_with_language(
                &ink, &lang,
            ));
            ctx.request_repaint();
        });
    }

    pub fn finish_recognition(&mut self) {
        let Some((doc_id, page_id, revision, rx)) = &self.recognition else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(crate::i18n::say("Recognition worker stopped").into()),
        };
        let target = (*doc_id, *page_id, *revision);
        self.recognition = None;
        let Ok(spans) = result else {
            self.notify(result.unwrap_err());
            return;
        };
        let Some(doc) = self
            .open_docs
            .iter_mut()
            .find(|d| d.notebook.id == target.0 && d.notebook.revision == target.2)
        else {
            self.notify("Document changed during recognition. Run recognition again.");
            return;
        };
        let Some(i) = doc.notebook.pages.iter().position(|p| p.id == target.1) else {
            return;
        };
        let count = spans.len();
        doc.push_undo_snapshot(i);
        doc.notebook.pages[i].recognized_ink = spans;
        doc.notebook.pages[i].bump_dirty();
        self.notify(match count {
            0 => crate::i18n::say("There is no handwriting to read on this page").to_owned(),
            1 => crate::i18n::say("Handwriting read: 1 line").to_owned(),
            n => crate::i18n::fill("Handwriting read: {n} lines", &[&n]),
        });
    }

    pub fn request_thumbnail(&mut self, ctx: &egui::Context, id: Uuid, stamp: i64) {
        if !self.thumb_pending.insert((id, stamp)) {
            return;
        }
        let tx = self.thumb_req_tx.get_or_insert_with(|| {
            let (req_tx, req_rx) = mpsc::channel::<(Uuid, i64, egui::Context)>();
            let res_tx = self.thumb_res_tx.clone();
            let _ = std::thread::Builder::new()
                .name("thumb-loader".into())
                .stack_size(4 * 1024 * 1024)
                .spawn(move || {
                    while let Ok((nb_id, ts, c)) = req_rx.recv() {
                        let img = crate::model::archive::load_first_thumbnail_png(nb_id)
                            .and_then(|bytes| image::load_from_memory(&bytes).ok())
                            .and_then(|decoded| {
                                let bounded = if decoded.width() > 256 || decoded.height() > 256 {
                                    decoded.thumbnail(256, 256)
                                } else {
                                    decoded
                                };
                                let rgba = bounded.to_rgba8();
                                let sz = [rgba.width() as usize, rgba.height() as usize];
                                crate::engine::pdf_view::safe_color_image_rgba(sz, rgba.as_raw())
                            });
                        if res_tx.send((nb_id, ts, img)).is_err() {
                            break;
                        }
                        c.request_repaint();
                    }
                });
            req_tx
        });
        let send_ok = tx.send((id, stamp, ctx.clone())).is_ok();
        if !send_ok {
            self.thumb_pending.remove(&(id, stamp));
            self.thumb_req_tx = None;
        }
    }

    pub fn poll_thumbs(&mut self, ctx: &egui::Context) {
        while let Ok((id, stamp, img)) = self.thumb_res_rx.try_recv() {
            self.thumb_pending.remove(&(id, stamp));
            let stale = self
                .lib_thumbs
                .get(&id)
                .is_some_and(|(existing, _)| *existing > stamp);
            if stale {
                continue;
            }
            let tex = img.and_then(|ci| {
                crate::engine::pdf_view::safe_load_texture(
                    ctx,
                    format!("thumb_{id}"),
                    ci,
                    egui::TextureOptions::LINEAR,
                )
            });
            // Keep library thumbnail VRAM bounded to 64 resident textures using oldest-stamp eviction.
            const MAX_LIB_THUMBS: usize = 64;
            if self.lib_thumbs.len() >= MAX_LIB_THUMBS
                && !self.lib_thumbs.contains_key(&id)
                && let Some(evict_id) = self
                    .lib_thumbs
                    .iter()
                    .filter(|&(&k, _)| k != id)
                    .min_by_key(|(_, (st, _))| *st)
                    .map(|(&k, _)| k)
            {
                self.lib_thumbs.remove(&evict_id);
            }
            self.lib_thumbs.insert(id, (stamp, tex));
        }
    }

    /// Looks for a new version once, in the background, and tells when it is ready.
    pub fn update_by_itself(&mut self, ctx: &egui::Context) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        // Tests do not go online.
        if cfg!(test) || !self.tools.update_by_itself {
            return;
        }
        ONCE.call_once(|| {
            use crate::engine::updater;
            let ctx = ctx.clone();
            crate::engine::job_pool::JobPool::global().spawn_background(move || {
                updater::clean_up();
                let Some(version) = updater::by_itself() else {
                    return;
                };
                let say = if updater::waiting().is_some() {
                    "Version {} is ready. It is installed when you close NoteTypeSys"
                } else {
                    "Version {} is there. You find it in Settings, under Storage & speed"
                };
                tell(&ctx, crate::i18n::fill(say, &[&version]), None);
                ctx.request_repaint();
            });
        });
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast_ui.say(msg, None);
    }

    /// A message with an Undo button, for actions that remove the user's work.
    pub fn notify_undoable(&mut self, msg: impl Into<String>, undo: Undo) {
        self.toast_ui.say(msg, Some(undo));
    }
}

fn told_id() -> egui::Id {
    egui::Id::unique("notesys_told")
}

type Told = Vec<(String, Option<Undo>)>;

/// Says something from a place that has no hold of the app.
pub fn tell(ctx: &egui::Context, msg: impl Into<String>, undo: Option<Undo>) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Told>(told_id())
            .push((msg.into(), undo))
    });
    ctx.request_repaint();
}

/// What was said since the last time.
pub fn take_told(ctx: &egui::Context) -> Vec<(String, Option<Undo>)> {
    ctx.data_mut(|d| d.remove_temp::<Told>(told_id()))
        .unwrap_or_default()
}

/// How a message should look, from what it says.
pub(super) fn toast_kind(msg: &str) -> super::toast::Kind {
    use super::toast::Kind;
    let lower = crate::i18n::back(msg).to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&[
        "error",
        "failed",
        "cannot",
        "could not",
        "invalid",
        "corrupt",
        "stopped",
    ]) {
        Kind::Error
    } else if has(&["warning", "missing", "unavailable"]) {
        Kind::Warning
    } else if has(&[
        "converted",
        "task complete",
        "flight complete",
        "landed",
        "unlocked",
    ]) || super::orb::is_success_message(msg)
    {
        Kind::Success
    } else {
        Kind::Info
    }
}

#[cfg(test)]
mod toolbar_order_tests {
    use super::*;
    use crate::model::archive::{NotebookAssets, load_notes_archive, save_notes_archive};
    use crate::model::document::{Notebook, Page, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn deleted_page_is_recoverable_after_archive_round_trip() {
        let mut nb = Notebook::quick_scratchpad(None);
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::MusicStaff,
            PaperTheme::Cream,
        ));
        let id = nb.pages[1].id;
        let mut doc = OpenDocument::new(nb, NotebookAssets::default());
        doc.trash_page(1);
        assert_eq!(doc.notebook.pages.len(), 1);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recovery.notes");
        save_notes_archive(&path, &doc.notebook, &doc.assets).unwrap();
        let (nb, assets) = load_notes_archive(&path).unwrap();
        let mut reopened = OpenDocument::new(nb, assets);
        reopened.recover_page(0);
        assert_eq!(reopened.active_page, 1);
        assert_eq!(reopened.notebook.pages[1].id, id);
        assert_eq!(
            reopened.notebook.pages[1].template,
            PaperTemplate::MusicStaff
        );
        assert!(reopened.notebook.deleted_pages.is_empty());
    }

    #[test]
    fn toolbar_order_repairs_itself() {
        assert_eq!(normalize_toolbar_order(&[]), (0..12).collect::<Vec<u8>>());
        assert_eq!(
            normalize_toolbar_order(&[3, 3, 99, 0]),
            vec![3, 0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11]
        );
    }
}

#[cfg(test)]
mod export_worker_tests {
    use super::*;

    #[test]
    fn background_export_reports_its_result_and_rejects_overlapping_jobs() {
        let _ = crate::bench::test_data_dir();
        let ctx = egui::Context::default();
        let mut app = NoteSysApp::with_context(&ctx, None);
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        app.spawn_export("Working…", move || {
            let _ = go_rx.recv();
            let tmp = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
            Ok(("Exported 3 pages as Vector PDF".to_owned(), Some(tmp)))
        });
        assert_eq!(
            app.toast_ui.current.as_ref().map(|t| t.0.as_str()),
            Some("Working…")
        );
        // A second request while the first is running is refused instead of queued or blocked.
        assert!(app.export_busy());
        app.poll_exports();
        assert!(
            app.export_backup.export_worker.is_some(),
            "an unfinished job must stay pending, never be joined"
        );
        go_tx.send(()).ok();
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while app.export_backup.export_worker.is_some() && Instant::now() < deadline {
            app.poll_exports();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.export_backup.export_worker.is_none());
        assert_eq!(
            app.toast_ui.current.as_ref().map(|t| t.0.as_str()),
            Some("Exported 3 pages as Vector PDF")
        );
        assert_eq!(
            app.export_backup.print_files.len(),
            1,
            "the print temp file must outlive the job"
        );

        app.spawn_export("Working…", || Err("Export failed: disk full".into()));
        while app.export_backup.export_worker.is_some() {
            app.poll_exports();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            app.toast_ui.current.as_ref().map(|t| t.0.as_str()),
            Some("Export failed: disk full")
        );
    }
}

#[cfg(test)]
mod save_debounce_tests {
    use super::*;
    use crate::model::archive::{NotebookAssets, notebook_archive_path};
    use crate::model::document::Notebook;
    use std::time::Duration;

    #[test]
    fn a_loading_page_remains_unavailable_until_its_original_replaces_it() {
        let mut d = OpenDocument::new(Notebook::quick_scratchpad(None), NotebookAssets::default());
        let page_id = d.notebook.pages[0].id;
        d.unhydrated_pages.insert(page_id);
        assert!(!d.page_is_ready(0));
        assert!(!d.page_is_ready(1));
        d.unhydrated_pages.remove(&page_id);
        assert!(d.page_is_ready(0));
    }

    #[test]
    fn a_save_waits_for_a_quiet_moment_but_never_longer_than_ten() {
        let mut d = OpenDocument::new(Notebook::quick_scratchpad(None), NotebookAssets::default());
        let t0 = Instant::now();
        // nothing unsaved: never due for a save by itself (the caller checks `dirty`)
        d.track_edits(t0);
        assert!(d.dirty_since.is_none());
        d.dirty = true;
        d.track_edits(t0);
        assert!(
            !d.save_due(t0 + Duration::from_millis(300)),
            "too soon after the edit"
        );
        assert!(
            d.save_due(t0 + Duration::from_millis(1050)),
            "quiet for a second"
        );
        // keep editing: every change restarts the quiet period
        d.notebook.pages[0].ink_rev += 1;
        d.track_edits(t0 + Duration::from_millis(900));
        assert!(!d.save_due(t0 + Duration::from_millis(1500)));
        d.notebook.pages[0].ink_rev += 1;
        d.track_edits(t0 + Duration::from_millis(9800));
        assert!(
            !d.save_due(t0 + Duration::from_millis(9900)),
            "still being edited"
        );
        assert!(
            d.save_due(t0 + Duration::from_millis(10_050)),
            "the cap forces a save during continuous writing"
        );
        d.save_status = SaveStatus::Failed {
            rev: 0,
            error: String::new(),
        };
        d.last_saved = t0;
        assert!(
            !d.save_due(t0 + Duration::from_secs(20)),
            "a failed save pauses"
        );
        assert!(d.save_due(t0 + Duration::from_secs(31)));
    }

    #[test]
    fn an_open_document_is_saved_while_it_stays_open() {
        let _ = crate::bench::test_data_dir();
        let ctx = egui::Context::default();
        let mut app = NoteSysApp::with_context(&ctx, None);
        let mut d = OpenDocument::new(Notebook::quick_scratchpad(None), NotebookAssets::default());
        assert_eq!(
            d.save_status,
            SaveStatus::Saved {
                rev: d.notebook.revision
            }
        );
        let nb_id = d.notebook.id;
        d.dirty = true;
        d.notebook.touch();
        app.open_docs.push(d);
        let now = Instant::now();
        assert!(
            app.autosave_tick(now),
            "nothing is written while you are still at it"
        );
        assert!(!app.autosave_tick(now + SAVE_QUIET));
        app.finish_background_saves(Duration::from_secs(30));
        assert!(notebook_archive_path(nb_id).exists());
        assert!(matches!(
            app.open_docs[0].save_status,
            SaveStatus::Saved { .. }
        ));
        app.close_tab(0);
        assert!(app.open_docs.is_empty());
        assert!(notebook_archive_path(nb_id).exists());
    }

    #[test]
    fn evict_inactive_tab_textures_clears_pdf_and_quadtrees_without_images() {
        let _ = crate::bench::test_data_dir();
        let ctx = egui::Context::default();
        let mut app = NoteSysApp::with_context(&ctx, None);
        let mut d0 = OpenDocument::new(Notebook::quick_scratchpad(None), NotebookAssets::default());
        let mut d1 = OpenDocument::new(Notebook::quick_scratchpad(None), NotebookAssets::default());
        d0.ensure_quadtree(0);
        d1.ensure_quadtree(0);
        assert!(d0.textures.is_empty() && d0.quadtrees[0].is_some());
        assert!(d1.quadtrees[0].is_some());
        app.open_docs.push(d0);
        app.open_docs.push(d1);
        app.active_tab = 1;
        app.evict_inactive_tab_textures();
        assert!(
            app.open_docs[0].quadtrees[0].is_none(),
            "inactive tab quadtree evicted even when doc.textures is empty"
        );
        assert!(
            app.open_docs[1].quadtrees[0].is_some(),
            "active tab quadtree preserved"
        );
    }
}
