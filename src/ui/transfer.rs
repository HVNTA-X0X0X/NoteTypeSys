//! Dropping files onto NoteTypeSys: the hover overlay, the automatic GoodNotes -> `.notesysnote`
//! conversion on a worker thread, and the import report.

use std::collections::HashSet;
use std::path::PathBuf;

use egui::RichText;
use uuid::Uuid;

use super::state::NoteSysApp;
use super::theme::*;
use crate::model::library::NotebookMeta;

/// Files that go through the converter (the rest use the ordinary importers).
pub fn is_conversion_input(p: &std::path::Path) -> bool {
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    p.is_dir()
        || matches!(
            ext.as_str(),
            "goodnotes"
                | "note"
                | "ntb"
                | "zip"
                | "notesysnote"
                | "inkside"
                | "md"
                | "markdown"
                | "docx"
                | "rtf"
                | "xlsx"
                | "csv"
                | "pptx"
                | "ppt"
                | "txt"
                | "json"
        )
}

pub use crate::model::places::{ensure_folder_path, folder_path_names};

pub struct PdfImportPassword {
    path: PathBuf,
    folder: Option<Uuid>,
    workspace: String,
    password: String,
    wrong: bool,
}

pub enum PdfImportUpdate {
    Pages(usize, usize),
    NeedsPassword(PdfImportPassword),
    Finished(
        Result<
            (
                crate::model::document::Notebook,
                crate::model::archive::NotebookAssets,
            ),
            String,
        >,
    ),
}

impl NoteSysApp {
    pub fn start_pdf_drop(&mut self, path: PathBuf, ctx: &egui::Context) {
        let folder = self.library_ui.current_folder_id;
        let workspace = self.library.active_workspace.clone();
        self.start_pdf_drop_with_password(path, folder, workspace, None, ctx);
    }

    fn start_pdf_drop_with_password(
        &mut self,
        path: PathBuf,
        folder: Option<Uuid>,
        workspace: String,
        password: Option<String>,
        ctx: &egui::Context,
    ) {
        let label = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if self.import_ui.pdf_drop.is_some() {
            self.notify("A PDF is already being imported");
            return;
        }
        let ctx = ctx.clone();
        let wake = ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.import_ui.pdf_drop = Some(rx);
        super::file_drop::started(&ctx, label, std::fs::metadata(&path).ok().map(|m| m.len()));
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            crate::perf::lower_background_thread_priority();
            let retry_workspace = workspace.clone();
            let had_password = password.is_some();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let is_archive = path.extension().and_then(|s| s.to_str()).is_some_and(|e| {
                    e.eq_ignore_ascii_case("notes") || e.eq_ignore_ascii_case("notesysnote")
                });
                if is_archive {
                    let (mut nb, assets) = crate::model::archive::load_notes_archive(&path)?;
                    nb.id = Uuid::new_v4();
                    nb.folder_id = folder;
                    nb.workspace = workspace;
                    Ok((nb, assets))
                } else {
                    crate::engine::pdf_io::import_pdf_file_with_progress_and_password(
                        &path,
                        password.as_deref(),
                        folder,
                        workspace,
                        |done, total| {
                            if done == total || done.is_multiple_of(16) {
                                let _ = tx.send(PdfImportUpdate::Pages(done, total));
                                wake.request_repaint();
                            }
                        },
                    )
                }
            }))
            .unwrap_or_else(|_| {
                Err(crate::i18n::say("Import encountered a malformed file.").to_owned())
            });
            let update = if result
                .as_ref()
                .is_err_and(|e| e.ends_with(crate::engine::pdf_files::LOCKED))
            {
                PdfImportUpdate::NeedsPassword(PdfImportPassword {
                    path,
                    folder,
                    workspace: retry_workspace,
                    password: String::new(),
                    wrong: had_password,
                })
            } else {
                PdfImportUpdate::Finished(result)
            };
            let _ = tx.send(update);
            wake.request_repaint();
        });
    }

    pub fn poll_pdf_drop(&mut self, ctx: &egui::Context) {
        if let Some(mut request) = self.import_ui.pdf_password.take() {
            use crate::i18n::say;
            use crate::ui::widgets::{group, row, sheet};
            let out = sheet(
                ctx,
                "pdf_import_password",
                "This file has a password",
                "Import",
                420.0,
                320.0,
                |ui| {
                    ui.label(
                        RichText::new(say("The imported notebook will not be password protected."))
                            .color(text_secondary()),
                    );
                    ui.add_space(8.0);
                    group(ui, "", "", |ui| {
                        row(ui, true, say("Password"), |ui| {
                            ui.add(
                                line_edit(&mut request.password)
                                    .password(true)
                                    .desired_width(200.0),
                            );
                        });
                    });
                    if request.wrong {
                        ui.label(
                            RichText::new(say("That password is not right."))
                                .color(status_danger()),
                        );
                    }
                },
            );
            if out.cancel {
                ctx.request_repaint();
            } else if out.done {
                self.start_pdf_drop_with_password(
                    request.path,
                    request.folder,
                    request.workspace,
                    Some(request.password),
                    ctx,
                );
                return;
            } else {
                self.import_ui.pdf_password = Some(request);
                return;
            }
        }
        if self.import_ui.pdf_drop.is_none()
            && let Some(next_path) = self.import_ui.pending_pdf_imports.pop_front()
        {
            self.start_pdf_drop(next_path, ctx);
        }
        let Some(rx) = &self.import_ui.pdf_drop else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(PdfImportUpdate::Pages(done, total)) => {
                    super::file_drop::progress(done, total, "pages")
                }
                Ok(PdfImportUpdate::NeedsPassword(request)) => {
                    self.import_ui.pdf_drop = None;
                    super::file_drop::finished(ctx, false);
                    self.import_ui.pdf_password = Some(request);
                    ctx.request_repaint();
                    return;
                }
                Ok(PdfImportUpdate::Finished(result)) => {
                    self.import_ui.pdf_drop = None;
                    super::file_drop::finished(ctx, result.is_ok());
                    match result {
                        Ok((notebook, assets)) => {
                            let pcount = notebook.pages.len();
                            let lcount: usize =
                                notebook.pages.iter().map(|p| p.pdf_links.len()).sum();
                            let is_pdf = notebook.is_pdf_document;
                            self.create_and_open_notebook(notebook, assets);
                            if is_pdf {
                                self.notify(crate::i18n::fill(
                                    "Imported PDF ({}, {})",
                                    &[
                                        &(crate::ui::count_of(pcount, "page")),
                                        &(crate::ui::count_of(lcount, "link")),
                                    ],
                                ));
                            } else {
                                self.notify(crate::i18n::fill(
                                    "Imported notebook ({})",
                                    &[&(crate::ui::count_of(pcount, "page"))],
                                ));
                            }
                        }
                        Err(error) => self.notify(error),
                    }
                    if let Some(next_path) = self.import_ui.pending_pdf_imports.pop_front() {
                        self.start_pdf_drop(next_path, ctx);
                    }
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.import_ui.pdf_drop = None;
                    super::file_drop::finished(ctx, false);
                    self.notify("PDF import worker stopped");
                    return;
                }
            }
        }
    }

    /// Convert dropped files and folders in the background. Writes `.notesysnote` files into the library.
    pub fn start_migration(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let base = folder_path_names(&self.library, self.library_ui.current_folder_id);
        self.run_migration(ctx, move || {
            let mut scan = crate::migrate::scan(&paths);
            for job in &mut scan.jobs {
                job.folders = base.iter().chain(job.folders.iter()).cloned().collect();
            }
            scan
        });
    }

    fn run_migration(
        &mut self,
        ctx: &egui::Context,
        prepare: impl FnOnce() -> crate::migrate::Scan + Send + 'static,
    ) {
        let wake = ctx.clone();
        if self.import_ui.migration_rx.is_some() {
            self.notify("Still converting the previous drop");
            return;
        }
        let workspace = self.library.active_workspace.clone();
        let existing: HashSet<(Vec<String>, String)> = self
            .library
            .notebooks
            .iter()
            .filter(|n| !n.trashed && n.workspace == workspace)
            .map(|n| {
                (
                    folder_path_names(&self.library, n.folder_id),
                    n.title.clone(),
                )
            })
            .collect();
        let data = crate::model::archive::app_data_dir();
        let (tx, rx) = std::sync::mpsc::channel();
        self.import_ui.migration_rx = Some(rx);
        let (progress, counts) = std::sync::mpsc::channel();
        self.import_ui.migration_progress = Some(counts);
        let held = crate::model::places::hold();
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            let _held = held;
            let scan = prepare();
            // What was dropped stays where it is, so it needs no copy in `imports/originals`.
            let report = crate::migrate::run(
                &scan,
                &data.join("notebooks"),
                None,
                &existing,
                &|done, total| {
                    let _ = progress.send((done, total));
                    wake.request_repaint();
                },
            );
            // Library entries are built here, off the UI thread, from the files just written.
            let metas: Vec<NotebookMeta> = report
                .converted
                .iter()
                .filter_map(|w| {
                    let (nb, _) = crate::model::archive::load_notes_archive(&w.file).ok()?;
                    let mut m = crate::model::archive::build_notebook_meta(&nb, w.size);
                    m.workspace = workspace.clone();
                    Some(m)
                })
                .collect();
            let _ = tx.send((report, metas));
        });
    }

    /// Take a finished conversion (call every frame).
    pub fn poll_migration(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.import_ui.migration_rx else {
            return;
        };
        if self.import_ui.pdf_drop.is_none()
            && let Some((done, total)) = self
                .import_ui
                .migration_progress
                .as_ref()
                .and_then(|p| p.try_iter().max())
        {
            super::file_drop::progress(
                done,
                total,
                if total == 1 {
                    crate::i18n::say("file")
                } else {
                    crate::i18n::say("files")
                },
            );
        }
        let (report, metas) = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.import_ui.migration_rx = None;
                if self.import_ui.pdf_drop.is_none() {
                    super::file_drop::finished(ctx, false);
                }
                self.notify("Import failed. The converter stopped unexpectedly.");
                return;
            }
        };
        self.import_ui.migration_rx = None;
        if self.import_ui.pdf_drop.is_none() {
            super::file_drop::finished(
                ctx,
                report.failed.is_empty() && !report.converted.is_empty(),
            );
        }
        for mut meta in metas {
            let Some(w) = report.converted.iter().find(|w| w.id == meta.id) else {
                continue;
            };
            meta.folder_id = ensure_folder_path(&mut self.library, &w.folders, &meta.workspace);
            self.library.notebooks.push(meta);
            // The new file goes to the cloud like any other change.
            super::cloud_page::note_saved(self, w.id);
        }
        self.persist_library();
        self.notify(report.headline());
        // One note: open it. Several: show them in the library, with the report to read.
        if let [w] = report.converted.as_slice() {
            if report.failed.is_empty() {
                self.open_notebook_by_id(w.id, None);
            }
        } else if let Some(w) = report.converted.first() {
            self.library_ui.current_folder_id = self
                .library
                .notebooks
                .iter()
                .find(|n| n.id == w.id)
                .and_then(|n| n.folder_id);
            self.screen = super::state::AppScreen::Library;
        }
        if !report.warnings().is_empty() || report.converted.len() > 1 || !report.failed.is_empty()
        {
            self.import_ui.migration_report = Some(report);
        }
    }
}

/// The overlay shown while files are dragged over the window.
pub fn show_drop_overlay(ctx: &egui::Context, app: &mut NoteSysApp) {
    app.import_ui.drop_hover = ctx.input(|i| {
        i.raw
            .hovered_files
            .iter()
            .map(|f| {
                f.path
                    .as_ref()
                    .map(|p| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    })
                    .unwrap_or_else(|| f.mime.clone())
            })
            .collect()
    });
    if std::env::var_os("NOTESYS_FAKE_HOVER").is_some() {
        app.import_ui.drop_hover = vec!["Lecture 4.goodnotes".into()];
    }
    let names = &app.import_ui.drop_hover;
    let hint = if names.is_empty() {
        ""
    } else {
        let on_page = app.screen == super::state::AppScreen::Workspace
            && app.active_doc().is_some_and(|d| {
                d.notebook.kind != crate::model::document::DocumentKind::TextDocument
            });
        drop_hint(names, on_page, ctx.input(|i| i.modifiers.shift))
    };
    super::file_drop::show(ctx, names, hint);
}

/// What letting go of these files will do.
fn drop_hint(names: &[String], on_page: bool, shift: bool) -> &'static str {
    let any = |kinds: &[&str]| {
        names.iter().any(|n| {
            let ext = n.rsplit_once('.').map_or("", |(_, e)| e);
            kinds.iter().any(|k| ext.eq_ignore_ascii_case(k))
        })
    };
    let image = any(&["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif"])
        || names.iter().any(|n| n.starts_with("image/"));
    if any(&["brush", "brushset"]) {
        crate::i18n::say("Adds the brushes to your pens")
    } else if on_page && image {
        crate::i18n::say("Goes on the page where you let go")
    } else if on_page && any(&["txt", "md", "markdown"]) {
        crate::i18n::say("Becomes a text box on the page")
    } else if on_page && any(&["pdf"]) {
        if shift {
            crate::i18n::say("Adds its pages to this notebook")
        } else {
            crate::i18n::say("Opens as a notebook. Hold Shift to add its pages here")
        }
    } else if any(&["goodnotes", "note", "ntb", "zip"]) {
        crate::i18n::say("Converts to notebooks, folders included")
    } else if names.iter().any(|n| !n.is_empty() && !n.contains('.')) {
        crate::i18n::say("Opens the folder in Knowledge")
    } else {
        crate::i18n::say("Notes, PDF, Office files, images or a folder")
    }
}

/// The import report: what was converted, which folders were kept, how many assets, every warning.
pub fn show_report(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(report) = app.import_ui.migration_report.clone() else {
        return;
    };
    let mut retry = false;
    let out = super::widgets::settings_sheet(
        ctx,
        "migration_import_report",
        "Import Report",
        "Done",
        500.0,
        520.0,
        |ui| {
            ui.label(
                RichText::new(report.headline())
                    .size(FONT_ROW)
                    .strong()
                    .color(text_primary()),
            );
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::fill("{} note(s) converted · {} folder(s) kept · {} file(s) carried inside the notes", &[&report.converted.len(), &(report.folders().len()), &report.assets()])).size(FONT_SUBTITLE).color(text_secondary()));
            ui.add_space(10.0);
            super::widgets::group(ui, "Converted Notes", "", |ui| {
                for (i, w) in report.converted.iter().enumerate() {
                    let where_ = if w.folders.is_empty() {
                        String::new()
                    } else {
                        format!("({})", w.folders.join(" / "))
                    };
                    super::widgets::menu_item(
                        ui,
                        i == 0,
                        Some(super::icons::IconKind::Check),
                        &format!("{} \u{2192} {}", w.display, w.out_name),
                        (!where_.is_empty()).then_some(where_.as_str()),
                        super::widgets::Trail::None,
                    );
                }
            });
            let warnings = report.warnings();
            if !warnings.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(crate::i18n::say("Warnings"))
                        .size(FONT_SECTION)
                        .strong()
                        .color(ACCENT_DANGER),
                );
                ui.add_space(4.0);
                for w in warnings {
                    ui.label(RichText::new(w).size(FONT_SUBTITLE).color(text_secondary()));
                }
                if !report.retry_jobs.is_empty() {
                    retry = ui
                        .add_enabled(
                            app.import_ui.migration_rx.is_none(),
                            egui::Button::new(crate::i18n::say("Retry failed imports")),
                        )
                        .clicked();
                }
            }
        },
    );
    if retry {
        app.import_ui.migration_report = None;
        super::file_drop::started(ctx, crate::i18n::say("the files that failed").into(), None);
        app.run_migration(ctx, move || {
            let mut scan = crate::migrate::Scan::default();
            scan.jobs = report.retry_jobs;
            scan
        });
    } else if out.done || out.cancel {
        app.import_ui.migration_report = None;
    }
}
