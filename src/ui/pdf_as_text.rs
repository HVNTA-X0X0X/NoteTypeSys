//! "Edit a PDF as text": the words, tables and pictures of a PDF become a new text document. The PDF
//! itself stays as it is.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};

use egui::RichText;

use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, group, row, sheet};
use crate::engine::job_pool::JobPool;
use crate::engine::pdf_files::{LOCKED, Source};
use crate::engine::pdf_searchable::Progress;
use crate::engine::pdf_to_word::{TextDocument, to_document};
use crate::i18n::{fill, heard, say};

const TITLE: &str = "Edit a PDF as text";

#[derive(Clone)]
enum From {
    File(PathBuf),
    /// The PDF of an open notebook, under the notebook's name.
    Open(String, Arc<Vec<u8>>),
    /// Already opened by the PDF tools.
    Read(Arc<Source>),
}

struct Done {
    document: TextDocument,
    /// Kept to be handed to "PDF to search" if the file is a scan.
    source: Arc<Source>,
}

enum Failed {
    /// It needs a password, or the one given was wrong.
    Locked,
    Other(String),
}

enum Step {
    /// Waits for the frame that knows the open notebooks.
    OpenNotebook,
    Start(From),
    Working(Job),
    Password(From, String, bool),
    Scan(Box<Done>),
    Failed(String),
}

struct Job {
    from: From,
    /// A password was given, so another question means that it was wrong.
    tried: bool,
    progress: Arc<Progress>,
    rx: mpsc::Receiver<Result<Done, Failed>>,
}

thread_local! {
    static STEP: RefCell<Option<Step>> = const { RefCell::new(None) };
}

fn set(step: Step) {
    STEP.with_borrow_mut(|s| *s = Some(step));
}

/// Asks for a PDF and opens it as a new text document.
pub fn choose() {
    let picked = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .pick_file();
    if let Some(path) = picked {
        set(Step::Start(From::File(path)));
    }
}

/// The same for a file that is already read.
pub fn from_source(source: Arc<Source>) {
    set(Step::Start(From::Read(source)));
}

/// The same for the PDF of the notebook that is open.
pub fn from_open_notebook() {
    set(Step::OpenNotebook);
}

fn open_pdf(app: &mut NoteSysApp) -> Option<From> {
    let doc = app.open_docs.get_mut(app.active_tab)?;
    let page = doc
        .notebook
        .pages
        .iter()
        .find(|p| p.pdf_page_index.is_some())?;
    let key = page.pdf_asset.as_deref().unwrap_or("source.pdf").to_owned();
    let bytes = match doc.assets.files.get_arc(&key) {
        Some(bytes) => bytes.clone(),
        None => doc.assets.files.materialize_lazy(&key)?,
    };
    Some(From::Open(doc.notebook.title.clone(), bytes))
}

fn read(from: &From, password: Option<&str>) -> Result<Arc<Source>, Failed> {
    let (name, bytes) = match from {
        From::Read(source) => return Ok(source.clone()),
        From::File(path) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let bytes = std::fs::read(path)
                .map_err(|e| Failed::Other(fill("“{name}” cannot be read: {e}", &[&name, &e])))?;
            (name.into_owned(), bytes)
        }
        From::Open(title, bytes) => (format!("{title}.pdf"), bytes.to_vec()),
    };
    let source = match password {
        Some(password) => Source::open_locked(&name, bytes, password),
        None => Source::open(&name, bytes),
    };
    source.map(Arc::new).map_err(|e| {
        if e.ends_with(LOCKED) {
            Failed::Locked
        } else {
            Failed::Other(heard(&e).into_owned())
        }
    })
}

/// Reads and converts in the background.
fn start(ctx: &egui::Context, from: From, password: Option<String>) -> Step {
    let progress = Arc::new(Progress::default());
    let (tx, rx) = mpsc::channel();
    let (job, watch, ctx) = (from.clone(), progress.clone(), ctx.clone());
    let tried = password.is_some();
    JobPool::global().spawn_background(move || {
        let done = read(&job, password.as_deref()).and_then(|source| {
            let document =
                to_document(&source, &watch).map_err(|e| Failed::Other(heard(&e).into_owned()))?;
            Ok(Done { document, source })
        });
        let _ = tx.send(done);
        ctx.request_repaint();
    });
    Step::Working(Job {
        from,
        tried,
        progress,
        rx,
    })
}

fn create(app: &mut NoteSysApp, document: TextDocument) {
    let (notebook, assets) = document.into_notebook(app.library_ui.current_folder_id);
    app.create_and_open_notebook(notebook, assets);
    app.notify(say(
        "Opened as a text document. Lines and pages may break elsewhere than in the PDF, which stays as it is.",
    ));
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(step) = STEP.take() else { return };
    let next = match step {
        Step::OpenNotebook => open_pdf(app).map(Step::Start),
        Step::Start(from) => Some(start(ctx, from, None)),
        Step::Working(job) => working(ctx, app, job),
        Step::Password(from, mut password, wrong) => {
            let out = sheet(
                ctx,
                "pdf_as_text_password",
                "This file has a password",
                "Open",
                420.0,
                260.0,
                |ui| {
                    group(ui, "", "", |ui| {
                        row(ui, true, say("Password"), |ui| {
                            let field = line_edit(&mut password).password(true);
                            ui.add(field.desired_width(200.0));
                        });
                    });
                    if wrong {
                        let text = RichText::new(say("That password is not right."));
                        ui.label(text.size(13.0).color(status_danger()));
                    }
                },
            );
            if out.cancel {
                None
            } else if out.done {
                Some(start(ctx, from, Some(password)))
            } else {
                Some(Step::Password(from, password, wrong))
            }
        }
        Step::Scan(done) => scan(ctx, app, done),
        Step::Failed(why) => {
            let out = sheet(
                ctx,
                "pdf_as_text_failed",
                TITLE,
                "Done",
                420.0,
                260.0,
                |ui| {
                    ui.label(RichText::new(&why).color(ACCENT_DANGER));
                },
            );
            (!out.done && !out.cancel).then_some(Step::Failed(why))
        }
    };
    // A dialog opened meanwhile may have asked for another file.
    STEP.with_borrow_mut(|s| {
        if s.is_none() {
            *s = next;
        }
    });
}

fn working(ctx: &egui::Context, app: &mut NoteSysApp, job: Job) -> Option<Step> {
    let stopped = job.progress.stop.load(Ordering::Relaxed);
    match job.rx.try_recv() {
        Ok(_) if stopped => return None,
        Ok(Ok(done)) if done.document.scan => return Some(Step::Scan(Box::new(done))),
        Ok(Ok(done)) => {
            create(app, done.document);
            return None;
        }
        Ok(Err(Failed::Locked)) => {
            return Some(Step::Password(job.from, String::new(), job.tried));
        }
        Ok(Err(Failed::Other(why))) => return Some(Step::Failed(why)),
        Err(mpsc::TryRecvError::Disconnected) => {
            return Some(Step::Failed(
                say("This PDF could not be processed").to_owned(),
            ));
        }
        Err(mpsc::TryRecvError::Empty) => {}
    }
    let out = sheet(ctx, "pdf_as_text", TITLE, "Stop", 420.0, 300.0, |ui| {
        ui.label(
            RichText::new(say(
                "Lines and pages may break elsewhere than in the PDF. The PDF stays as it is.",
            ))
            .color(text_secondary()),
        );
        ui.add_space(8.0);
        let done = job.progress.done.load(Ordering::Relaxed);
        let total = job.progress.total.load(Ordering::Relaxed);
        ui.horizontal(|ui| {
            ui.spinner();
            let text = if total == 0 || done >= total {
                say("Working\u{2026}").to_owned()
            } else {
                fill("Page {} of {total}", &[&(done + 1), &total])
            };
            ui.label(RichText::new(text).color(text_primary()));
        });
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    if out.done || out.cancel {
        job.progress.stop.store(true, Ordering::Relaxed);
        return None;
    }
    Some(Step::Working(job))
}

fn scan(ctx: &egui::Context, app: &mut NoteSysApp, done: Box<Done>) -> Option<Step> {
    let (mut search, mut anyway) = (false, false);
    let out = sheet(ctx, "pdf_as_text_scan", TITLE, "Done", 460.0, 320.0, |ui| {
        ui.label(
            RichText::new(say(
                "This PDF is a scan: its pages are pictures without text. Make a PDF to search first, then open that one as text.",
            ))
            .color(text_primary()),
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            search = action_button(ui, None, say("A PDF to search"), true).clicked();
            anyway = action_button(ui, None, say("Open the pictures anyway"), false).clicked();
        });
    });
    if search {
        super::pdf_files::open_searchable_with(done.source);
        return None;
    }
    if anyway {
        create(app, done.document);
        return None;
    }
    (!out.done && !out.cancel).then_some(Step::Scan(done))
}
