//! Global Command Palette (`Ctrl+K` / `Ctrl+Shift+P`) across Notebooks, Knowledge,
//! Capture, Focus Flight, navigation, and notebook tools.
//!
//! Fast path: static command descriptors avoid per-frame `String` allocations, results cap early at
//! `MAX_RESULTS` without cloning the notebook catalog, and the popup sizes dynamically to its viewport.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Align2, Color32, CornerRadius, Frame, Key, Margin, RichText, Stroke, Vec2};

use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::*;
use crate::engine::everywhere;
use crate::engine::knowledge_standalone::KnowledgeSection;
use crate::i18n::Said as _;

static PALETTE_OPEN: AtomicBool = AtomicBool::new(false);
static PALETTE_JUST_OPENED: AtomicBool = AtomicBool::new(false);
const QUERY_KEY: &str = "notesys_global_cmd_palette_query";
const MAX_RESULTS: usize = 16;

pub fn toggle(ctx: &egui::Context) {
    let was = PALETTE_OPEN.fetch_xor(true, Ordering::Relaxed);
    if !was {
        PALETTE_JUST_OPENED.store(true, Ordering::Relaxed);
        FOUND.take();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(QUERY_KEY), String::new()));
    }
}

thread_local! {
    /// What was found for the words typed last. Looking again in every frame would be waste.
    static FOUND: std::cell::RefCell<(String, Vec<everywhere::Found>)> = const {
        std::cell::RefCell::new((String::new(), Vec::new()))
    };
}

#[derive(Clone, Copy)]
enum Action {
    Go(everywhere::Place),
    Plugin(u16, u16),
    OpenNotebook(uuid::Uuid),
    QuickNote,
    DraftsCapture,
    DailyKnowledge,
    Knowledge(KnowledgeSection),
    FocusFlight(u16),
    OpenFocusFlightTheater,
    Calculator,
    EditTogether,
    ToggleAudioRecording,
    ToggleDictation,
    NewCalendarEvent,
    ImportIcs,
    ExportIcs,
    NewTextDocument,
    NewNotebook,
    NewWhiteboard,
    NewKnowledgeNote,
    ToggleSidebar,
    FindInDocument,
    ToggleSplit,
    TogglePopout,
    PasteInkside,
    ToggleLowPower,
    ToggleExamMode,
    SaveSubjectWorkspace,
    RestoreSubjectWorkspace(uuid::Uuid),
    AcademicNotation,
    Molecule,
    PageLocalUndo,
    PageLocalRedo,
    TimeMachine,
    Keybindings,
    PageReformat,
    InsertSpaceDivider,
    ToggleStrokeNodeEdit,
    PictureCards,
    WriteToday,
    PdfCompare,
    PdfFiles,
    CompressPdf,
    PdfToWord,
    PdfSearchable,
    PdfPages,
    WebClipper,
    InsertSmartField(u8),
    ResetNotesy,
    ToggleBorderlessFullscreen,
    ToggleMatrixBg,
    OpenWorkspaceLinks,
    OpenNotes2Latex,
    ToggleDarkMode,
    LibraryHome,
    SavedForLater,
    ToggleScratchpadOverlay,
    OpenGrapherCas,
    ToggleSnapshotMarquee,
    OpenPageCropDialog,
    OpenRevisionSnapshots,
    OpenPdfFormsAndEncrypt,
    OpenCoverInscription,
    OpenToolbarProfiles,
    OpenPortableUpdater,
    ToggleTimeKeeper,
    ToggleFocusMode,
    OpenAnkiFsrs,
    StudyThis,
    CourseOutline,
    VideoNotes,
    OpenStemLab,
    School(super::school::Tab),
    LessonNow,
    Organize(super::organize::Ask),
    ReopenTab,
    EditStyle,
    Scan,
    OpenMermaidStudio,
    OpenBibtexManager,
    OpenPdfOutlineEditor,
    OpenExcerptMindMap,
    OpenAudioStudio,
    OpenGlobalSnip,
    OpenSemanticSearch,
    OpenReactiveCells,
    OpenMusicSynth,
    OpenEpubReader,
    OpenMacros,
    RunMacro(uuid::Uuid),
    OpenWinShell,
    Settings,
    HelpFaqs,
}

const STATIC_COMMANDS: &[(&str, &str, Action)] = &[
    (
        "Share",
        "Edit Together in This Network",
        Action::EditTogether,
    ),
    (
        "Study",
        "Calculator, units and currencies",
        Action::Calculator,
    ),
    (
        "Focus",
        "Open Focus Flight Theater",
        Action::OpenFocusFlightTheater,
    ),
    (
        "Focus",
        "Start 25-minute Focus Flight (ZRH → NRT)",
        Action::FocusFlight(25),
    ),
    (
        "Focus",
        "Start 50-minute Deep Work Flight",
        Action::FocusFlight(50),
    ),
    (
        "Audio",
        "Start / Stop Audio Recording Drawer",
        Action::ToggleAudioRecording,
    ),
    (
        "Voice",
        "Toggle Speech-to-Text Dictation (Ctrl+Shift+M)",
        Action::ToggleDictation,
    ),
    (
        "Calendar",
        "Go to calendar",
        Action::Knowledge(KnowledgeSection::Calendar),
    ),
    ("Calendar", "New Calendar Event", Action::NewCalendarEvent),
    ("Calendar", "Import Calendar (.ics)…", Action::ImportIcs),
    ("Calendar", "Export Calendar (.ics)…", Action::ExportIcs),
    ("Create", "New Text Document", Action::NewTextDocument),
    ("Create", "New Notebook", Action::NewNotebook),
    ("Create", "New Whiteboard", Action::NewWhiteboard),
    ("Create", "New Knowledge Note", Action::NewKnowledgeNote),
    (
        "Capture",
        "Quick Capture (Ctrl+Shift+N)",
        Action::DraftsCapture,
    ),
    ("Capture", "New Quick Scratchpad Note", Action::QuickNote),
    (
        "Capture",
        "Paste .inkside as Editable Handwriting",
        Action::PasteInkside,
    ),
    ("Knowledge", "Write on today's page", Action::WriteToday),
    (
        "Knowledge",
        "Go to Knowledge home",
        Action::Knowledge(KnowledgeSection::Today),
    ),
    (
        "Knowledge",
        "Go to the journal",
        Action::Knowledge(KnowledgeSection::Journal),
    ),
    (
        "Knowledge",
        "Go to boards",
        Action::Knowledge(KnowledgeSection::Tiles),
    ),
    (
        "Knowledge",
        "Go to pages",
        Action::Knowledge(KnowledgeSection::Notes),
    ),
    (
        "Knowledge",
        "Go to tasks",
        Action::Knowledge(KnowledgeSection::Tasks),
    ),
    (
        "Knowledge",
        "Go to databases",
        Action::Knowledge(KnowledgeSection::Bases),
    ),
    (
        "Knowledge",
        "Go to canvas",
        Action::Knowledge(KnowledgeSection::Canvas),
    ),
    (
        "Knowledge",
        "Go to graph",
        Action::Knowledge(KnowledgeSection::Graph),
    ),
    ("Knowledge", "Open Today's Planner", Action::DailyKnowledge),
    ("Workspace", "Toggle Sidebar", Action::ToggleSidebar),
    (
        "Workspace",
        "Find in Document (Ctrl+F)",
        Action::FindInDocument,
    ),
    (
        "Workspace",
        "Toggle Split Screen (Side-by-Side / Stacked)",
        Action::ToggleSplit,
    ),
    (
        "Workspace",
        "Pop Out Active Notebook to Second Window",
        Action::TogglePopout,
    ),
    (
        "Canvas",
        "Show or hide the scratchpad (N)",
        Action::ToggleScratchpadOverlay,
    ),
    (
        "Math",
        "Graph a function or solve algebra",
        Action::OpenGrapherCas,
    ),
    (
        "Canvas",
        "Copy part of the page as a picture",
        Action::ToggleSnapshotMarquee,
    ),
    ("PDF", "Crop pages", Action::OpenPageCropDialog),
    (
        "History",
        "Saved versions of this notebook",
        Action::OpenRevisionSnapshots,
    ),
    (
        "PDF",
        "Fill in a form or export with a password",
        Action::OpenPdfFormsAndEncrypt,
    ),
    (
        "Library",
        "Edit the cover text and symbol",
        Action::OpenCoverInscription,
    ),
    ("Toolbar", "Toolbar profiles", Action::OpenToolbarProfiles),
    (
        "System",
        "Desktop shortcut and background sync",
        Action::OpenPortableUpdater,
    ),
    (
        "Study",
        "Show or hide the study timer",
        Action::ToggleTimeKeeper,
    ),
    (
        "Workspace",
        "Focus mode (four-finger tap)",
        Action::ToggleFocusMode,
    ),
    (
        "Study",
        "Summary, quiz, cards and questions for this notebook or page",
        Action::StudyThis,
    ),
    (
        "Calendar",
        "Course outline to calendar (syllabus)",
        Action::CourseOutline,
    ),
    (
        "Knowledge",
        "Page from a video's transcript (YouTube)",
        Action::VideoNotes,
    ),
    (
        "Study",
        "Review the cards that are due",
        Action::OpenAnkiFsrs,
    ),
    ("STEM", "Chemistry, units and solids", Action::OpenStemLab),
    (
        "Study",
        "Open the notebook for this lesson",
        Action::LessonNow,
    ),
    (
        "Library",
        "Manage tags",
        Action::Organize(super::organize::Ask::Tags),
    ),
    (
        "Library",
        "New smart folder",
        Action::Organize(super::organize::Ask::SmartFolder),
    ),
    (
        "Library",
        "Find duplicates",
        Action::Organize(super::organize::Ask::Twins),
    ),
    ("Workspace", "Reopen closed tab", Action::ReopenTab),
    ("Library", "Scan with a scanner", Action::Scan),
    (
        "Knowledge",
        "Page from my own template",
        Action::Organize(super::organize::Ask::PageFromTemplate),
    ),
    (
        "Knowledge",
        "Save as a website",
        Action::Organize(super::organize::Ask::Publish),
    ),
    ("Knowledge", "Edit my style sheet", Action::EditStyle),
    (
        "Study",
        "Timetable",
        Action::School(super::school::Tab::Timetable),
    ),
    (
        "Study",
        "Exams and study plan",
        Action::School(super::school::Tab::Exams),
    ),
    (
        "Study",
        "Grades and averages",
        Action::School(super::school::Tab::Grades),
    ),
    (
        "Study",
        "Study time per subject",
        Action::School(super::school::Tab::Time),
    ),
    (
        "Study",
        "Periodic table and formulas",
        Action::School(super::school::Tab::LookUp),
    ),
    (
        "Diagrams",
        "Draw a diagram from text (Mermaid)",
        Action::OpenMermaidStudio,
    ),
    (
        "Citations",
        "Citations (BibTeX, APA, IEEE, MLA, Chicago)",
        Action::OpenBibtexManager,
    ),
    (
        "PDF",
        "Edit the PDF outline or split by chapter",
        Action::OpenPdfOutlineEditor,
    ),
    (
        "Knowledge",
        "Mind map of excerpts",
        Action::OpenExcerptMindMap,
    ),
    ("Audio", "Edit a recording", Action::OpenAudioStudio),
    (
        "Capture",
        "Read text or maths from the screen (Ctrl+Alt+S)",
        Action::OpenGlobalSnip,
    ),
    (
        "Search",
        "Search open notes by meaning",
        Action::OpenSemanticSearch,
    ),
    (
        "STEM",
        "Calculation cells and Jupyter files",
        Action::OpenReactiveCells,
    ),
    (
        "Music",
        "Play notation and metronome",
        Action::OpenMusicSynth,
    ),
    ("Reading", "Read an EPUB book", Action::OpenEpubReader),
    ("Automation", "Macros", Action::OpenMacros),
    (
        "System",
        "Links to notes and file types in Windows",
        Action::OpenWinShell,
    ),
    (
        "Notation",
        "Insert maths, chemistry or music notation",
        Action::AcademicNotation,
    ),
    ("Notation", "Draw a molecule", Action::Molecule),
    ("History", "Page history", Action::TimeMachine),
    ("History", "Undo on Active Page Only", Action::PageLocalUndo),
    ("History", "Redo on Active Page Only", Action::PageLocalRedo),
    (
        "Ink",
        "Make or remove space on the page",
        Action::InsertSpaceDivider,
    ),
    (
        "Ink",
        "Edit the points of a stroke",
        Action::ToggleStrokeNodeEdit,
    ),
    (
        "Page",
        "Reformat Page Size (A4 / A5 / Letter)",
        Action::PageReformat,
    ),
    (
        "Smart Paper",
        "Insert Smart Paper Checkbox Field",
        Action::InsertSmartField(0),
    ),
    (
        "Smart Paper",
        "Insert Smart Paper Study Timer Field",
        Action::InsertSmartField(1),
    ),
    ("Study", "Cards from a picture", Action::PictureCards),
    ("PDF", "Combine or split PDF files", Action::PdfFiles),
    ("PDF", "Compress a PDF file", Action::CompressPdf),
    ("PDF", "Turn a PDF into a Word document", Action::PdfToWord),
    (
        "PDF",
        "Make a scanned PDF searchable",
        Action::PdfSearchable,
    ),
    ("PDF", "Page numbers, note space, booklet", Action::PdfPages),
    ("PDF", "Check, clean or sign a PDF file", Action::PdfFiles),
    (
        "Research",
        "Side-by-Side Document Compare",
        Action::PdfCompare,
    ),
    ("Capture", "Save a web page", Action::WebClipper),
    ("System", "Keyboard Shortcuts", Action::Keybindings),
    (
        "Workspace",
        "Save Current Tabs & Deck as Subject Workspace",
        Action::SaveSubjectWorkspace,
    ),
    (
        "Window",
        "Toggle Borderless Fullscreen (F11 / Alt+Enter)",
        Action::ToggleBorderlessFullscreen,
    ),
    (
        "Appearance",
        "Toggle Matrix Trail Background",
        Action::ToggleMatrixBg,
    ),
    (
        "Knowledge",
        "Open Workspace Links, Backlinks & JSON Canvas",
        Action::OpenWorkspaceLinks,
    ),
    (
        "LaTeX",
        "Convert Active Page to LaTeX (notes2latex)",
        Action::OpenNotes2Latex,
    ),
    (
        "Appearance",
        "Toggle Dark / Light Mode",
        Action::ToggleDarkMode,
    ),
    ("Navigation", "Go to Library Home", Action::LibraryHome),
    (
        "Navigation",
        "Go to Saved for Later (Favorites)",
        Action::SavedForLater,
    ),
    ("Navigation", "Open Settings", Action::Settings),
    ("System", "Help & FAQs", Action::HelpFaqs),
    (
        "Mascot",
        "Reset Notebro Position to Corner",
        Action::ResetNotesy,
    ),
];

#[inline]
fn matches_needle_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    crate::ui::nsm::contains_ascii_ci(haystack, needle_lower)
        || crate::engine::fuzzy::fuzzy_match(needle_lower, haystack).is_some()
}

type PaletteResults<'a> = smallvec::SmallVec<[(&'static str, Cow<'a, str>, Action); MAX_RESULTS]>;

fn push_if_match<'a>(
    results: &mut PaletteResults<'a>,
    cat: &'static str,
    title: Cow<'a, str>,
    action: Action,
    needle: &str,
) {
    if results.len() < MAX_RESULTS
        && (matches_needle_ascii_ci(title.as_ref(), needle) || matches_needle_ascii_ci(cat, needle))
    {
        results.push((cat, title, action));
    }
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !PALETTE_OPEN.load(Ordering::Relaxed) {
        return;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        PALETTE_OPEN.store(false, Ordering::Relaxed);
        return;
    }

    let query_id = egui::Id::unique(QUERY_KEY);
    let mut query = ctx
        .data(|d| d.get_temp::<String>(query_id))
        .unwrap_or_default();
    let needle = query.trim().to_ascii_lowercase();
    let mut close = false;

    // Early-capped matching without allocating all titles or cloning the full notebook list.
    let mut results: PaletteResults<'_> = smallvec::SmallVec::new();

    // Dynamic stateful toggles (borrowed static str, zero allocation)
    push_if_match(
        &mut results,
        crate::i18n::say("Study"),
        Cow::Borrowed(if app.study.exam_mode {
            crate::i18n::say("Exit Exam Mode (Restore Answers)")
        } else {
            crate::i18n::say("Enter Exam Mode (Conceal Answers & Tape)")
        }),
        Action::ToggleExamMode,
        &needle,
    );
    push_if_match(
        &mut results,
        "System",
        Cow::Borrowed(if app.tools.low_power {
            crate::i18n::say("Disable Low-Power Mode")
        } else {
            crate::i18n::say("Enable Low-Power Mode")
        }),
        Action::ToggleLowPower,
        &needle,
    );

    if !needle.is_empty() && app.screen == AppScreen::Workspace {
        for (plugin, command, label) in super::plugins::commands() {
            let action = Action::Plugin(plugin, command);
            push_if_match(
                &mut results,
                crate::i18n::say("Plugin"),
                Cow::Owned(label),
                action,
                &needle,
            );
        }
        for (id, name) in super::macros::list() {
            let action = Action::RunMacro(id);
            push_if_match(
                &mut results,
                crate::i18n::say("Macro"),
                Cow::Owned(name),
                action,
                &needle,
            );
        }
    }

    for &(cat, title, action) in STATIC_COMMANDS {
        if results.len() >= MAX_RESULTS {
            break;
        }
        let (cat, own) = (crate::i18n::say(cat), crate::i18n::say(title));
        // The English name finds a command in every language.
        if matches_needle_ascii_ci(title, &needle) {
            results.push((cat, Cow::Borrowed(own), action));
        } else {
            push_if_match(&mut results, cat, Cow::Borrowed(own), action, &needle);
        }
    }

    if results.len() < MAX_RESULTS {
        for sw in &app.library.subject_workspaces {
            if results.len() >= MAX_RESULTS {
                break;
            }
            if matches_needle_ascii_ci(&sw.name, &needle)
                || matches_needle_ascii_ci(crate::i18n::say("Subject"), &needle)
            {
                results.push((
                    crate::i18n::say("Subject"),
                    Cow::Owned(crate::i18n::fill(
                        "Restore Subject Workspace: {}",
                        &[&sw.name],
                    )),
                    Action::RestoreSubjectWorkspace(sw.id),
                ));
            }
        }
    }

    if results.len() < MAX_RESULTS {
        let active_nbs: Vec<&crate::model::library::NotebookMeta> = app
            .library
            .notebooks
            .iter()
            .filter(|m| !m.trashed && m.workspace == app.library.active_workspace)
            .collect();
        if needle.len() >= 2 && !active_nbs.is_empty() {
            let pairs: Vec<(&str, &str)> = active_nbs
                .iter()
                .map(|m| {
                    let body = app
                        .open_docs
                        .iter()
                        .find(|d| d.notebook.id == m.id)
                        .map_or("", |d| d.notebook.flow_text.as_str());
                    (m.title.as_str(), body)
                })
                .collect();
            let ranked = crate::engine::memory_graph::hybrid_search_notes(
                &pairs,
                &needle,
                MAX_RESULTS - results.len(),
            );
            for (idx, _) in ranked {
                if results.len() >= MAX_RESULTS {
                    break;
                }
                let meta = active_nbs[idx];
                results.push((
                    crate::i18n::say("Notebook"),
                    Cow::Borrowed(meta.title.as_str()),
                    Action::OpenNotebook(meta.id),
                ));
            }
        } else {
            for meta in active_nbs {
                if results.len() >= MAX_RESULTS {
                    break;
                }
                push_if_match(
                    &mut results,
                    crate::i18n::say("Notebook"),
                    Cow::Borrowed(meta.title.as_str()),
                    Action::OpenNotebook(meta.id),
                    &needle,
                );
            }
        }
    }

    // What is written inside of everything comes after the names.
    FOUND.with_borrow_mut(|(of, found)| {
        if *of != needle {
            of.clone_from(&needle);
            *found = everywhere::search(&app.library, &app.knowledge_space, &needle);
        }
        results.extend(found.iter().map(|f| {
            let kind = match f.place {
                everywhere::Place::Notebook(..) => crate::i18n::say("Notebook"),
                everywhere::Place::Note(..) => crate::i18n::say("Page"),
                everywhere::Place::Deck(_) => crate::i18n::say("Card"),
                everywhere::Place::Task(_) => crate::i18n::say("Task"),
                everywhere::Place::Event(_) => crate::i18n::say("Event"),
            };
            let title = format!("{}  \u{b7}  {}", f.name, f.text);
            (kind, Cow::Owned(title), Action::Go(f.place))
        }));
    });

    let mut chosen_action: Option<Action> = None;
    let mut pending_thumbnail = None;
    let sel_id = egui::Id::unique("notesys_cmd_palette_sel");
    let mut sel_pos = ctx.data(|d| d.get_temp::<usize>(sel_id)).unwrap_or(0);
    let mut nav_moved = false;
    if !results.is_empty() {
        sel_pos = sel_pos.min(results.len() - 1);
        if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            sel_pos = (sel_pos + 1) % results.len();
            nav_moved = true;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            sel_pos = (sel_pos + results.len() - 1) % results.len();
            nav_moved = true;
        }
        ctx.data_mut(|d| d.insert_temp(sel_id, sel_pos));
    } else {
        sel_pos = 0;
    }

    let screen = ctx.content_rect();
    let palette_w = (screen.width() - 48.0).clamp(320.0, 544.0);
    // The click that opened the palette lands outside it and must not close it again.
    let just_opened = PALETTE_JUST_OPENED.load(Ordering::Relaxed);
    let list_max_h = (screen.height() * 0.44).clamp(160.0, 320.0);
    let top_y = (screen.height() * 0.10).clamp(48.0, 88.0);

    let area = egui::Area::new(egui::Id::unique("notesys_cmd_palette_area"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, top_y))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            super::surfaces::frame(ui, 16, super::surfaces::Elevation::Sheet, Margin::same(16), |ui| {
                ui.set_width(palette_w);
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                    super::icons::paint_icon(
                        ui.painter(),
                        icon,
                        super::icons::IconKind::Search,
                        text_muted(),
                    );
                    let resp = ui.add(
                        crate::ui::theme::line_edit(&mut query)
                            .frame(egui::Frame::NONE)
                            .hint_text(crate::i18n::say("Search notebooks, Knowledge, Pages, Settings…"))
                            .desired_width((ui.available_width() - 96.0).max(120.0)),
                    );
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, crate::i18n::say("Command Palette search")));
                    if PALETTE_JUST_OPENED.swap(false, Ordering::Relaxed) {
                        resp.request_focus();
                    }
                    super::nsm::keycap(ui, crate::i18n::say("Ctrl+K"));
                    super::nsm::keycap(ui, "ESC");
                });
                ui.add_space(4.0);
                let scope_queries = ["", crate::i18n::say("Navigation"), crate::i18n::say("Knowledge"), crate::i18n::say("Focus"), crate::i18n::say("System")];
                let mut scope_idx = scope_queries
                    .iter()
                    .position(|q| (q.is_empty() && needle.is_empty()) || (!q.is_empty() && needle == q.to_ascii_lowercase()))
                    .unwrap_or(0);
                if super::nsm::tabs(
                    ui,
                    egui::Id::unique("cmd_palette_scope_tabs"),
                    &mut scope_idx,
                    &[crate::i18n::say("All"), "Pages", crate::i18n::say("Knowledge"), crate::i18n::say("Focus"), crate::i18n::say("System")],
                ) {
                    query = scope_queries[scope_idx].to_owned();
                }
                if ctx.input(|i| i.key_pressed(Key::Enter))
                    && let Some((_, _, act)) = results.get(sel_pos).or_else(|| results.first())
                {
                    chosen_action = Some(*act);
                }
                if let Some(conv) = super::kokonut_suite::eval_student_unit_query(&query) {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(accent_color().gamma_multiply(0.14))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(12, 8))
                        .stroke(Stroke::new(1.0_f32, accent_color().gamma_multiply(0.35)))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(crate::i18n::say("CONVERT")).size(10.5).family(mono_family()).color(accent_ink()));
                                ui.add_space(8.0);
                                ui.label(RichText::new(&conv).size(14.0).family(mono_family()).strong().color(text_primary()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button(crate::i18n::say("Copy")).clicked() {
                                        ui.ctx().copy_text(conv.clone());
                                    }
                                });
                            });
                        });
                }
                ui.add_space(8.0);
                super::nsm::divider(ui, None);
                ui.add_space(4.0);
                let mut hovered_notebook = None;
                egui::ScrollArea::vertical().max_height(list_max_h).show(ui, |ui| {
                    if results.is_empty()
                        && super::empty::show(
                            ui,
                            super::icons::IconKind::Search,
                            crate::i18n::say("No matching commands"),
                            crate::i18n::say("Try another keyword or clear your filter to view all tools and notebooks."),
                            Some(crate::i18n::say("Clear filter")),
                        )
                    {
                        query.clear();
                    }
                    for (row_pos, (cat, title, action)) in results.iter().enumerate() {
                        let is_sel = row_pos == sel_pos;
                        let row_resp = Frame::new()
                            .fill(if is_sel { sidebar_active() } else { Color32::TRANSPARENT })
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 8))
                            .stroke(if is_sel {
                                Stroke::new(1.0_f32, accent_color().gamma_multiply(0.38))
                            } else {
                                Stroke::NONE
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    // One column width for every category, so the titles line up.
                                    let (tag, _) = ui.allocate_exact_size(
                                        Vec2::new(80.0, 20.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        tag,
                                        CornerRadius::same(8),
                                        accent_color().gamma_multiply(0.14),
                                    );
                                    ui.painter().text(
                                        tag.center(),
                                        Align2::CENTER_CENTER,
                                        *cat,
                                        egui::FontId::new(10.5, mono_family()),
                                        accent_ink(),
                                    );
                                    ui.add_space(6.0);
                                    let words = RichText::new(title.as_ref())
                                        .size(13.0)
                                        .family(if is_sel {
                                            semibold_family()
                                        } else {
                                            egui::FontFamily::Proportional
                                        })
                                        .color(text_primary());
                                    ui.add(egui::Label::new(words).truncate());
                                });
                            });
                        if is_sel {
                            let r = row_resp.response.rect;
                            let rail = egui::Rect::from_min_size(
                                egui::pos2(r.left() + 4.0, r.center().y - 8.0),
                                Vec2::new(3.0, 16.0),
                            );
                            ui.painter().rect_filled(rail, 2.0_f32, accent_color());
                            if nav_moved {
                                row_resp.response.scroll_to_me(Some(egui::Align::Center));
                            }
                        }
                        let response = row_resp.response.interact(egui::Sense::click());
                        if !nav_moved && response.hovered() && let Action::OpenNotebook(id) = action {
                            hovered_notebook = Some(*id);
                        }
                        if response.clicked() {
                            chosen_action = Some(*action);
                        }
                    }
                });
                let preview = hovered_notebook.or_else(|| match results.get(sel_pos).map(|row| row.2) {
                    Some(Action::OpenNotebook(id)) => Some(id),
                    _ => None,
                });
                if let Some(meta) = preview.and_then(|id| app.library.notebooks.iter().find(|meta| meta.id == id)) {
                    use super::nsm::{ButtonVariant, ControlStatus};
                    let stamp = meta.modified_at.timestamp();
                    let cached = (!meta.locked).then(|| app.lib_thumbs.get(&meta.id))
                        .flatten().filter(|(revision, _)| *revision == stamp);
                    super::nsm::card(ui, None, None, |ui| {
                        ui.horizontal(|ui| {
                            if let Some((_, Some(texture))) = cached {
                                ui.add(egui::Image::new((texture.id(), egui::vec2(50.0, 68.0))));
                            } else if !meta.locked && cached.is_none() {
                                pending_thumbnail = Some((meta.id, stamp));
                            }
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&meta.title).strong());
                                let pages = crate::ui::count_of(meta.page_count, "page");
                                super::nsm::status_badge(ui, ControlStatus::Idle,
                                    if meta.locked { crate::i18n::say("Password protected") } else { &pages });
                                if super::nsm::button(ui, (meta.id, "preview_open"), None,
                                    crate::i18n::say("Open notebook"), ButtonVariant::Secondary, 28.0).clicked()
                                {
                                    chosen_action = Some(Action::OpenNotebook(meta.id));
                                }
                            });
                        });
                    });
                }
                super::nsm::command_palette_footer(ui, results.len());
            });
        });
    super::motion::pop_layer(
        ctx,
        area.response.layer_id,
        egui::Id::unique("cmd_palette_bouncy_enter"),
        egui::Pos2::new(screen.center().x, top_y + 40.0),
        0.90,
    );
    if !just_opened
        && ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .pointer_interact_pos()
            .is_some_and(|p| !area.response.rect.contains(p))
    {
        close = true;
    }

    drop(results);
    if let Some((id, stamp)) = pending_thumbnail {
        app.request_thumbnail(ctx, id, stamp);
    }
    if let Some(action) = chosen_action {
        run(ctx, app, action);
        close = true;
    }

    ctx.data_mut(|d| d.insert_temp(query_id, query));
    if close {
        PALETTE_OPEN.store(false, Ordering::Relaxed);
    }
}

/// Opens the very place where something was found.
pub(super) fn go(ctx: &egui::Context, app: &mut NoteSysApp, place: everywhere::Place) {
    use everywhere::Place;
    match place {
        Place::Notebook(id, page) => {
            let words = FOUND.with_borrow(|(of, _)| of.clone());
            app.find_on_open = page.is_none().then_some((id, words));
            app.open_notebook_by_id(id, page);
        }
        Place::Note(page, block) => {
            app.screen = AppScreen::Library;
            super::study_view::open_page(ctx, app, page, Some(block));
        }
        Place::Deck(id) => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::StudyDecks;
            app.study.selected_deck_id = Some(id);
        }
        Place::Task(_) => run(ctx, app, Action::Knowledge(KnowledgeSection::Tasks)),
        Place::Event(id) => {
            let day = app.knowledge_space.events.iter().find(|e| e.id == id);
            let day = day.map(|e| e.date.clone());
            if let Some(day) = &day {
                app.knowledge_space.calendar_anchor_date.clone_from(day);
            }
            app.knowledge_space.calendar_selected_day = day;
            run(ctx, app, Action::Knowledge(KnowledgeSection::Calendar));
        }
    }
}

/// Do what a command says.
fn run(ctx: &egui::Context, app: &mut NoteSysApp, action: Action) {
    match action {
        Action::OpenNotebook(id) => app.open_notebook_by_id(id, None),
        Action::Go(place) => go(ctx, app, place),
        Action::QuickNote => app.create_quick_scratchpad(),
        Action::DraftsCapture => super::drafts_capture::open(ctx),
        Action::DailyKnowledge => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            app.knowledge_space.active_section = KnowledgeSection::Today;
        }
        Action::Knowledge(sec) => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            app.knowledge_space.active_section = sec;
        }
        Action::FocusFlight(mins) => {
            app.study.flight.quick_start(mins);
            app.notify(crate::i18n::fill(
                "Focus Flight started ({mins} min)",
                &[&mins],
            ));
        }
        Action::EditTogether => app.live.show(),
        Action::Calculator => app.calculator.toggle(ctx),
        Action::OpenFocusFlightTheater => {
            app.study.flight.open_theater();
        }
        Action::ToggleAudioRecording => {
            if app.screen == AppScreen::Workspace && !app.open_docs.is_empty() {
                app.split_ui.right_drawer =
                    if app.split_ui.right_drawer == super::state::RightDrawer::Audio {
                        super::state::RightDrawer::None
                    } else {
                        super::state::RightDrawer::Audio
                    };
            } else {
                app.toggle_dictation();
            }
        }
        Action::ToggleDictation => app.toggle_dictation(),
        Action::NewCalendarEvent => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            app.knowledge_space.active_section = KnowledgeSection::Calendar;
            super::calendar::open_new(ctx, &app.knowledge_space);
        }
        Action::ImportIcs => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            app.knowledge_space.active_section = KnowledgeSection::Calendar;
            super::calendar::import_dialog(&mut app.knowledge_space);
            if let Some(text) = app.knowledge_space.import_status.clone() {
                app.notify(text);
            }
        }
        Action::ExportIcs => {
            super::calendar::export_dialog(&app.knowledge_space, None);
        }
        Action::NewTextDocument => {
            let nb = crate::model::document::Notebook::new_text_document(
                crate::i18n::say("Untitled Text Document"),
                app.library_ui.current_folder_id,
            );
            app.create_and_open_notebook(nb, crate::model::archive::NotebookAssets::default());
        }
        Action::NewNotebook => {
            let nb = crate::model::document::Notebook::new(
                crate::i18n::say("Untitled Notebook"),
                app.library_ui.current_folder_id,
                crate::model::document::CoverStyle::Navy,
                crate::model::document::PaperSize::A4,
                crate::model::document::PaperTemplate::RuledNarrow,
                crate::model::document::PaperTheme::White,
            );
            app.create_and_open_notebook(nb, crate::model::archive::NotebookAssets::default());
        }
        Action::NewWhiteboard => {
            let mut nb = crate::model::document::Notebook::new(
                crate::i18n::say("Untitled Whiteboard"),
                app.library_ui.current_folder_id,
                crate::model::document::CoverStyle::Navy,
                crate::model::document::PaperSize::A4,
                crate::model::document::PaperTemplate::Dotted,
                crate::model::document::PaperTheme::White,
            );
            nb.kind = crate::model::document::DocumentKind::Whiteboard;
            app.create_and_open_notebook(nb, crate::model::archive::NotebookAssets::default());
        }
        Action::NewKnowledgeNote => {
            let mut n = crate::engine::knowledge_standalone::KnowledgeNote::default();
            n.title = crate::i18n::fill("Note {}", &[&(chrono::Local::now().said("%H:%M"))]);
            let id = n.id;
            app.knowledge_space.notes.insert(0, n.into());
            app.knowledge_space.active_note_id = Some(id);
            app.knowledge_space.active_section = KnowledgeSection::Notes;
            app.knowledge_space.dirty = true;
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
        }
        Action::ToggleSidebar => {
            app.split_ui.sidebar_open = !app.split_ui.sidebar_open;
        }
        Action::FindInDocument => {
            if let Some(doc) = app.active_doc_mut() {
                doc.doc_search_open = !doc.doc_search_open;
            }
        }
        Action::ToggleSplit => {
            if app.open_docs.len() >= 2 {
                app.split_ui.split_view = !app.split_ui.split_view;
                app.screen = AppScreen::Workspace;
            } else {
                app.split_ui.split_view = false;
                app.notify("Open another document to use Split View.");
            }
        }
        Action::TogglePopout => {
            if !app.open_docs.is_empty() {
                if app.split_ui.popout_tab == Some(app.active_tab) {
                    app.split_ui.popout_tab = None;
                } else {
                    app.split_ui.popout_tab = Some(app.active_tab);
                    app.split_ui.popout_page = app
                        .open_docs
                        .get(app.active_tab)
                        .map_or(0, |d| d.active_page);
                    app.split_ui.popout_zoom = 1.0;
                }
                app.screen = AppScreen::Workspace;
            }
        }
        Action::PasteInkside => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Documents;
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("inkside_paste_open"), true));
        }
        Action::ToggleLowPower => {
            app.tools.low_power = !app.tools.low_power;
            crate::perf::set_low_power(app.tools.low_power);
            app.ink_cache.clear();
            app.notify(if app.tools.low_power {
                crate::i18n::say("Low-Power Mode enabled")
            } else {
                crate::i18n::say("Standard Performance Mode enabled")
            });
        }
        Action::ToggleExamMode => app.toggle_exam_mode(),
        Action::SaveSubjectWorkspace => {
            let name = app
                .active_doc()
                .map(|d| d.notebook.title.clone())
                .unwrap_or_else(|| crate::i18n::say("Study Workspace").into());
            app.save_subject_workspace(name);
        }
        Action::RestoreSubjectWorkspace(id) => app.restore_subject_workspace(id),
        Action::AcademicNotation => super::notation_sheet::open(),
        Action::Molecule => super::molecule::open(app),
        Action::PageLocalUndo => super::toolbar_view::perform_page_local_undo(app),
        Action::PageLocalRedo => super::toolbar_view::perform_page_local_redo(app),
        Action::TimeMachine => super::time_machine::open(),
        Action::Keybindings => super::shortcuts::open(ctx),
        Action::Plugin(plugin, command) => super::plugins::run_command(app, plugin, command),
        Action::PageReformat => super::advanced_modals::open_page_reformat(),
        Action::InsertSpaceDivider => {
            if let Some(doc) = app.active_doc_mut()
                && let Some(pg) = doc.notebook.pages.get(doc.active_page)
            {
                let mid = pg.effective_dimensions_mm().1 * 0.5;
                doc.insert_space_divider_y = if doc.insert_space_divider_y.is_some() {
                    None
                } else {
                    Some(mid)
                };
            }
        }
        Action::ToggleStrokeNodeEdit => {
            if let Some(doc) = app.active_doc_mut() {
                doc.stroke_node_edit = !doc.stroke_node_edit;
                let on = doc.stroke_node_edit;
                app.notify(if on {
                    crate::i18n::say("Stroke Control-Point Editing ON — select 1 stroke with Lasso to drag nodes")
                } else {
                    crate::i18n::say("Stroke Control-Point Editing OFF")
                });
            }
        }
        Action::WriteToday => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            let today = chrono::Local::now().date_naive();
            super::knowledge_journal::write_today(ctx, &mut app.knowledge_space, today);
        }
        Action::PictureCards => super::picture_cards::open(app),
        Action::PdfFiles => super::pdf_files::open(ctx),
        Action::CompressPdf => super::pdf_files::open_compress(),
        Action::PdfToWord => super::pdf_files::open_to_word(),
        Action::PdfSearchable => super::pdf_files::open_searchable(),
        Action::PdfPages => super::pdf_files::open_arrange(),
        Action::PdfCompare => super::advanced_modals::open_pdf_compare(),
        Action::WebClipper => super::web_clip::open(app, None),
        Action::InsertSmartField(kind) => {
            if let Some(doc) = app.active_doc_mut()
                && doc.active_page < doc.notebook.pages.len()
            {
                let p = doc.active_page;
                doc.push_undo_snapshot(p);
                let f = if kind == 0 {
                    crate::model::document::SmartPaperField {
                        id: uuid::Uuid::new_v4(),
                        label: crate::i18n::say("Review Concept").into(),
                        x: 20.0,
                        y: 26.0 + (doc.notebook.pages[p].smart_fields.len() as f32) * 14.0,
                        width: 68.0,
                        height: 11.0,
                        kind: crate::model::document::SmartFieldKind::Checkbox { checked: false },
                    }
                } else {
                    crate::model::document::SmartPaperField {
                        id: uuid::Uuid::new_v4(),
                        label: crate::i18n::say("Study Timer").into(),
                        x: 110.0,
                        y: 26.0 + (doc.notebook.pages[p].smart_fields.len() as f32) * 14.0,
                        width: 68.0,
                        height: 11.0,
                        kind: crate::model::document::SmartFieldKind::StudyTimer {
                            target_secs: 1500,
                            elapsed_secs: 0,
                            running: false,
                        },
                    }
                };
                doc.notebook.pages[p].smart_fields.push(f);
                doc.notebook.touch();
                doc.dirty = true;
                app.notify("Inserted interactive Smart Paper field on page");
            }
        }
        Action::ResetNotesy => app.notesy.reset_position(),
        Action::ToggleBorderlessFullscreen => super::chrome::toggle_fullscreen(ctx),
        Action::ToggleMatrixBg => {
            let mut a = crate::appearance::get();
            a.show_matrix_bg = !a.show_matrix_bg;
            let on = a.show_matrix_bg;
            crate::appearance::set(a);
            app.notify(if on {
                crate::i18n::say("Matrix trail background enabled")
            } else {
                crate::i18n::say("Matrix trail background disabled")
            });
        }
        Action::OpenWorkspaceLinks => {
            super::links::Links::rebuild(app);
        }
        Action::OpenNotes2Latex => {
            super::canvas::selection_tools::open_notes2latex_sheet(ctx, app);
        }
        Action::ToggleDarkMode => {
            let dark_now = super::theme::is_dark();
            let next_mode = if dark_now { 1 } else { 2 };
            super::magic_ui::request_animated_theme_toggle(
                ctx,
                ctx.content_rect().center(),
                next_mode,
            );
            app.notify(if next_mode == 2 {
                crate::i18n::say("Dark mode enabled")
            } else {
                crate::i18n::say("Light mode enabled")
            });
        }
        Action::LibraryHome => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Documents;
        }
        Action::SavedForLater => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Favorites;
        }
        Action::ToggleScratchpadOverlay => super::studios::toggle_scratchpad(ctx),
        Action::OpenGrapherCas => super::studios::open_grapher_cas(ctx),
        Action::ToggleSnapshotMarquee => super::studios::toggle_snapshot_marquee(ctx),
        Action::OpenPageCropDialog => super::studios::open_crop_dialog(ctx),
        Action::OpenRevisionSnapshots => super::studios::open_snapshots_sheet(ctx),
        Action::OpenPdfFormsAndEncrypt => super::studios::open_pdf_tools_sheet(ctx),
        Action::OpenCoverInscription => super::studios::open_cover_inscription_sheet(ctx),
        Action::OpenToolbarProfiles => super::studios::open_toolbar_profiles_sheet(ctx),
        Action::OpenPortableUpdater => super::studios::open_updater_syncd_sheet(ctx),
        Action::ToggleTimeKeeper => super::studios::toggle_time_keeper(ctx),
        Action::StudyThis => crate::ui::study_tools::open(app),
        Action::CourseOutline => crate::ui::study_import::open_outline(app),
        Action::VideoNotes => crate::ui::study_import::open_video(app),
        Action::OpenAnkiFsrs => super::study_view::review_due(app),
        Action::School(tab) => super::school::show(app, tab),
        Action::LessonNow => super::school::open_lesson(app),
        Action::Organize(what) => super::organize::ask(ctx, app, what),
        Action::ReopenTab => app.reopen_tab(),
        Action::Scan => super::organize::scan(ctx, app),
        Action::EditStyle => super::knowledge_style::edit(app),
        Action::OpenStemLab => super::studios::open_stem_lab_sheet(ctx),
        Action::OpenMermaidStudio => super::studios::open_mermaid_studio_sheet(ctx),
        Action::OpenBibtexManager => super::studios::open_bibtex_sheet(ctx),
        Action::OpenPdfOutlineEditor => super::studios::open_outline_editor_sheet(ctx),
        Action::OpenExcerptMindMap => super::studios::open_excerpt_mindmap_sheet(ctx),
        Action::OpenAudioStudio => super::recording_edit::open(ctx),
        Action::OpenGlobalSnip => super::studios::open_global_snip_sheet(ctx),
        Action::OpenSemanticSearch => super::studios::open_semantic_search_sheet(ctx),
        Action::OpenReactiveCells => super::studios::open_reactive_cells_sheet(ctx),
        Action::OpenMusicSynth => super::studios::open_music_synth_sheet(ctx),
        Action::OpenEpubReader => super::studios::open_epub_reader_sheet(ctx),
        Action::RunMacro(id) => super::macros::run(app, id),
        Action::OpenMacros => super::macros::open(ctx),
        Action::OpenWinShell => super::studios::open_win_shell_sheet(ctx),
        Action::ToggleFocusMode => {
            app.tools.canvas_focus_mode = !app.tools.canvas_focus_mode;
            app.notify(if app.tools.canvas_focus_mode {
                crate::i18n::say("Focus Mode ON")
            } else {
                crate::i18n::say("Focus Mode OFF")
            });
        }
        Action::Settings => app.overlays_ui.settings_open = true,
        Action::HelpFaqs => super::help_faqs::open(),
    }
}

/// The commands whose name has all of `words` in it, for the search in Knowledge.
pub fn commands(words: &[String]) -> impl Iterator<Item = (usize, &'static str)> + '_ {
    let all = STATIC_COMMANDS.iter().enumerate();
    all.filter(move |(_, (_, name, action))| {
        let low = name.to_lowercase();
        // Places in Knowledge are found there already.
        !matches!(action, Action::Knowledge(_)) && words.iter().all(|w| low.contains(w))
    })
    .map(|(i, (_, name, _))| (i, *name))
}

pub fn run_command(ctx: &egui::Context, app: &mut NoteSysApp, index: usize) {
    if let Some((_, _, action)) = STATIC_COMMANDS.get(index) {
        run(ctx, app, *action);
    }
}
