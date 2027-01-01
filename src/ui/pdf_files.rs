//! The PDF files sheet: combine files and pick pages, split, compress, add
//! numbers or room for notes, make Word documents and searchable scans, clean and check, sign. It works on files
//! on the computer, without opening them as notebooks, and never changes the originals.

use crate::ui::spoken::Tip as _;
#[path = "pdf_files/more.rs"]
mod more;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use egui::{RichText, Ui};

use super::icons::IconKind;
use super::nsm;
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{
    action_button, dropdown_sized, group, row, segmented, settings_sheet, switch,
};
use crate::engine::job_pool::JobPool;
use crate::engine::pdf_crop::parse_page_range;
use crate::engine::pdf_files::{self, Cut, Pick, Source};
use crate::engine::pdf_layout::fronts_and_backs;
use crate::engine::pdf_shrink::{self, Detail};
use crate::engine::pdf_sign::{self, Checked, Identity, SignOptions};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Combine,
    Split,
    Compress,
    Arrange,
    Convert,
    Clean,
    Sign,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Squeeze {
    Exact,
    Fine,
    #[default]
    Middle,
    Small,
    /// To a size.
    Fit,
}

struct Listed {
    source: Arc<Source>,
    /// Like `1-3, 7`; all pages if empty.
    pages: String,
    turns: u8,
}

struct Single {
    source: Arc<Source>,
    folder: PathBuf,
    facts: Vec<(&'static str, String)>,
    signatures: Vec<Checked>,
}

enum Answer {
    Added(Vec<Source>, Vec<String>, Option<PathBuf>),
    One(Box<Single>),
    Smaller(Vec<u8>),
    Done(String, PathBuf),
    NeedsPassword(PathBuf, bool),
    Failed(String),
}

struct State {
    open: bool,
    tab: Tab,
    files: Vec<Listed>,
    marks: bool,
    /// The first two files are the fronts and the backs of a pile of paper.
    pile: bool,
    backwards: bool,
    one: Option<Single>,
    each: bool,
    every: usize,
    ranges: String,
    squeeze: Squeeze,
    /// In MB.
    limit: f64,
    smaller: Option<Arc<Vec<u8>>>,
    people: Option<Vec<Identity>>,
    person: usize,
    new_name: String,
    password: String,
    locked_pending: Option<(PathBuf, bool)>,
    pdf_password: String,
    options: SignOptions,
    more: more::More,
    problem: String,
    done: Option<(String, PathBuf)>,
    working: Option<mpsc::Receiver<Answer>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Combine,
            files: Vec::new(),
            marks: true,
            pile: false,
            backwards: true,
            one: None,
            each: true,
            every: 1,
            ranges: String::new(),
            squeeze: Squeeze::default(),
            limit: 10.0,
            smaller: None,
            people: None,
            person: 0,
            new_name: String::new(),
            password: String::new(),
            locked_pending: None,
            pdf_password: String::new(),
            options: SignOptions {
                visible: true,
                ..SignOptions::default()
            },
            more: more::More::default(),
            problem: String::new(),
            done: None,
            working: None,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

pub fn open(_ctx: &egui::Context) {
    STATE.with_borrow_mut(|s| s.open = true);
}

pub fn open_compress() {
    STATE.with_borrow_mut(|s| (s.open, s.tab) = (true, Tab::Compress));
}

pub fn open_to_word() {
    STATE.with_borrow_mut(|s| {
        (s.open, s.tab, s.more.convert) = (true, Tab::Convert, more::Convert::Word)
    });
}

pub fn open_searchable() {
    STATE.with_borrow_mut(|s| {
        (s.open, s.tab, s.more.convert) = (true, Tab::Convert, more::Convert::Search)
    });
}

/// "PDF to search" for a file that is read already.
pub fn open_searchable_with(source: Arc<Source>) {
    open_searchable();
    STATE.with_borrow_mut(|s| {
        s.more.sync_from(&source);
        s.one = Some(Single {
            folder: PathBuf::new(),
            facts: pdf_files::describe(&source),
            signatures: pdf_sign::check(&source.bytes).unwrap_or_default(),
            source,
        });
    });
}

pub fn open_arrange() {
    STATE.with_borrow_mut(|s| (s.open, s.tab) = (true, Tab::Arrange));
}

/// Takes the PDF files that were dropped on the sheet. False if it is not open.
pub fn drop_files(ctx: &egui::Context, paths: &[PathBuf]) -> bool {
    STATE.with_borrow_mut(|s| {
        if s.open {
            s.add(ctx, paths.to_vec());
        }
        s.open
    })
}

const MAX_COMBINE_BYTES: u64 = 128 << 20;
const MAX_PDF_READ_BYTES: u64 = 256 << 20;

fn read(path: &Path) -> Result<Source, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let size = std::fs::metadata(path)
        .map_err(|e| crate::i18n::fill("“{name}” cannot be read: {e}", &[&name, &e]))?
        .len();
    if size > MAX_PDF_READ_BYTES {
        return Err(crate::i18n::fill("“{name}” is too large to open", &[&name]));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| crate::i18n::fill("“{name}” cannot be read: {e}", &[&name, &e]))?;
    Source::open(&name, bytes)
}

fn read_any(path: &Path) -> Result<Source, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let size = std::fs::metadata(path)
        .map_err(|e| crate::i18n::fill("“{name}” cannot be read: {e}", &[&name, &e]))?
        .len();
    if size > MAX_COMBINE_BYTES {
        return Err(crate::i18n::fill(
            "“{name}” is too large to combine",
            &[&name],
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| crate::i18n::fill("“{name}” cannot be read: {e}", &[&name, &e]))?;
    Source::open_any(&name, bytes)
}

fn pdf_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("PDF", &["pdf"])
}

fn combine_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new()
        .add_filter(
            crate::i18n::say("PDF, pictures, text and Word"),
            &[
                "pdf", "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "txt", "md",
                "markdown", "csv", "log", "docx",
            ],
        )
        .add_filter("PDF", &["pdf"])
}

impl State {
    fn work(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Answer + Send + 'static) {
        self.problem.clear();
        self.done = None;
        let (tx, rx) = mpsc::channel();
        self.working = Some(rx);
        let ctx = ctx.clone();
        JobPool::global().spawn_background(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn add(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.working.is_some() || paths.is_empty() {
            return;
        }
        if self.tab == Tab::Combine {
            self.work(ctx, move || {
                let (mut good, mut bad) = (Vec::new(), Vec::new());
                let mut locked = None;
                for path in paths {
                    match read_any(&path) {
                        Ok(s) => good.push(s),
                        Err(e) if e.ends_with(pdf_files::LOCKED) && locked.is_none() => {
                            locked = Some(path);
                        }
                        Err(e) => bad.push(e),
                    }
                }
                Answer::Added(good, bad, locked)
            });
        } else if let Some(path) = paths.into_iter().next() {
            self.work(ctx, move || match read(&path) {
                Ok(source) => Answer::One(Box::new(Single {
                    folder: path.parent().unwrap_or(&path).to_owned(),
                    facts: pdf_files::describe(&source),
                    signatures: pdf_sign::check(&source.bytes).unwrap_or_default(),
                    source: Arc::new(source),
                })),
                Err(e) if e.ends_with(pdf_files::LOCKED) => Answer::NeedsPassword(path, false),
                Err(e) => Answer::Failed(e),
            });
        }
    }

    fn unlock_pending(&mut self, ctx: &egui::Context) {
        let Some((path, is_combine)) = self.locked_pending.clone() else {
            return;
        };
        let password = std::mem::take(&mut self.pdf_password);
        self.work(ctx, move || {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let opened = std::fs::metadata(&path)
                .map_err(|e| crate::i18n::fill("“{name}” cannot be read: {e}", &[&name, &e]))
                .and_then(|meta| {
                    if is_combine && meta.len() > MAX_COMBINE_BYTES {
                        return Err(crate::i18n::fill(
                            "“{name}” is too large to combine",
                            &[&name],
                        ));
                    }
                    if !is_combine && meta.len() > MAX_PDF_READ_BYTES {
                        return Err(crate::i18n::fill("“{name}” is too large to open", &[&name]));
                    }
                    let bytes = std::fs::read(&path).map_err(|e| {
                        crate::i18n::fill("“{name}” cannot be read: {e}", &[&name, &e])
                    })?;
                    if is_combine {
                        Source::open_any_locked(&name, bytes, &password)
                    } else {
                        Source::open_locked(&name, bytes, &password)
                    }
                });
            match opened {
                Ok(source) if is_combine => Answer::Added(vec![source], Vec::new(), None),
                Ok(source) => Answer::One(Box::new(Single {
                    folder: path.parent().unwrap_or(&path).to_owned(),
                    facts: pdf_files::describe(&source),
                    signatures: pdf_sign::check(&source.bytes).unwrap_or_default(),
                    source: Arc::new(source),
                })),
                Err(e) if e.ends_with(pdf_files::LOCKED) => Answer::NeedsPassword(path, is_combine),
                Err(e) => Answer::Failed(e),
            }
        });
    }

    /// Asks where to save, then makes the file in the background.
    fn save(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        make: impl FnOnce() -> Result<(Vec<u8>, String), String> + Send + 'static,
    ) {
        self.save_kind(ctx, "PDF", "pdf", name, make);
    }

    fn save_kind(
        &mut self,
        ctx: &egui::Context,
        kind: &str,
        ending: &str,
        name: &str,
        make: impl FnOnce() -> Result<(Vec<u8>, String), String> + Send + 'static,
    ) {
        let dialog = rfd::FileDialog::new().add_filter(kind, &[ending]);
        let mut dialog = dialog.set_file_name(name);
        let one = self.one.as_ref().filter(|_| self.tab != Tab::Combine);
        if let Some(one) = one.filter(|one| !one.folder.as_os_str().is_empty()) {
            dialog = dialog.set_directory(&one.folder);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        self.work(ctx, move || {
            let saved = make().and_then(|(bytes, said)| {
                crate::model::archive::write_file_atomically(&path, &bytes)?;
                Ok(said)
            });
            match saved {
                Ok(said) => Answer::Done(said, path),
                Err(e) => Answer::Failed(e),
            }
        });
    }

    fn take_answer(&mut self) {
        let Some(rx) = &self.working else { return };
        let answer = match rx.try_recv() {
            Ok(a) => a,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Answer::Failed(crate::i18n::say("This PDF could not be processed").to_owned())
            }
        };
        self.working = None;
        self.more.progress = None;
        match answer {
            Answer::Added(files, bad, locked) => {
                self.problem = bad.join("\n");
                self.files.extend(files.into_iter().map(|s| Listed {
                    source: Arc::new(s),
                    pages: String::new(),
                    turns: 0,
                }));
                if let Some(path) = locked {
                    self.locked_pending = Some((path, true));
                    self.problem =
                        crate::i18n::say("Enter the password to open this PDF.").to_owned();
                } else {
                    self.locked_pending = None;
                }
            }
            Answer::One(one) => {
                self.locked_pending = None;
                self.more.sync_from(&one.source);
                self.one = Some(*one);
                self.smaller = None;
            }
            Answer::Smaller(bytes) => self.smaller = Some(Arc::new(bytes)),
            Answer::Done(said, path) => self.done = Some((said, path)),
            Answer::NeedsPassword(path, is_combine) => {
                self.locked_pending = Some((path, is_combine));
                self.problem = crate::i18n::say("Enter the password to open this PDF.").to_owned();
            }
            Answer::Failed(e) => self.problem = e,
        }
    }
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !STATE.with_borrow(|s| s.open) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        s.take_answer();
        let title = crate::i18n::say("PDF files");
        let out = settings_sheet(ctx, "pdf_files", title, "Done", 640.0, 700.0, |ui| {
            let busy = s.working.is_some();
            let before = s.tab;
            ui.add_enabled_ui(!busy, |ui| {
                let tabs = [
                    (Tab::Combine, crate::i18n::say("Combine")),
                    (Tab::Split, crate::i18n::say("Split")),
                    (Tab::Compress, crate::i18n::say("Compress")),
                    (Tab::Arrange, crate::i18n::say("Pages")),
                    (Tab::Convert, crate::i18n::say("Convert")),
                    (Tab::Clean, crate::i18n::say("Clean")),
                    (Tab::Sign, crate::i18n::say("Sign")),
                ];
                segmented(ui, &mut s.tab, &tabs);
                if s.tab != before {
                    s.problem.clear();
                    s.done = None;
                }
                ui.add_space(4.0);
                match s.tab {
                    Tab::Combine => combine(ui, s),
                    tab => {
                        if chosen_file(ui, s) {
                            match tab {
                                Tab::Split => split(ui, s),
                                Tab::Compress => compress(ui, s),
                                Tab::Arrange => more::arrange(ui, s),
                                Tab::Convert => more::convert(ui, s, app),
                                Tab::Clean => clean(ui, s),
                                _ => sign(ui, s),
                            }
                        }
                    }
                }
            });
            ui.add_space(8.0);
            if let Some((ref locked_path, _)) = s.locked_pending.clone() {
                let locked_name = locked_path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                let mut unlock = false;
                let mut dismiss = false;
                group(ui, "", &locked_name, |ui| {
                    row(ui, true, crate::i18n::say("Password"), |ui| {
                        ui.add(
                            line_edit(&mut s.pdf_password)
                                .password(true)
                                .hint_text(crate::i18n::say("PDF password"))
                                .desired_width(180.0),
                        );
                        unlock =
                            action_button(ui, None, crate::i18n::say("Unlock"), true).clicked();
                        dismiss =
                            action_button(ui, None, crate::i18n::say("Cancel"), false).clicked();
                    });
                });
                if unlock {
                    s.unlock_pending(ctx);
                } else if dismiss {
                    s.locked_pending = None;
                    s.pdf_password.clear();
                    s.problem.clear();
                }
            }
            if s.working.is_some() {
                ui.horizontal(|ui| {
                    if s.more.progress.is_some() {
                        more::progress(ui, &s.more);
                    } else {
                        ui.spinner();
                        ui.label(
                            RichText::new(crate::i18n::say("Working…")).color(text_secondary()),
                        );
                    }
                });
            }
            if !s.problem.is_empty() {
                ui.label(RichText::new(&s.problem).color(ACCENT_DANGER));
            }
            if let Some((said, path)) = &s.done {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(said).color(text_primary()));
                    if ui.link(crate::i18n::say("Show in folder")).clicked() {
                        let folder = if path.is_dir() {
                            path
                        } else {
                            path.parent().unwrap_or(path)
                        };
                        super::settings::open_folder(folder);
                    }
                });
            }
        });
        if out.done || out.cancel {
            if let Some(p) = &s.more.progress {
                p.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // Files stay in the list only while something is still being made from them.
            *s = State {
                tab: s.tab,
                ..State::default()
            };
        }
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(text_secondary()));
}

fn combine(ui: &mut Ui, s: &mut State) {
    hint(
        ui,
        crate::i18n::say(
            "Put PDFs, pictures, text or Word files together, leave pages out or turn them. Drop files here or add them. The originals stay as they are.",
        ),
    );
    let (mut up, mut drop) = (None, None);
    let mut picks = Vec::new();
    if !s.files.is_empty() {
        let last = s.files.len();
        for (i, file) in s.files.iter_mut().enumerate() {
            let count = file.source.page_count();
            let pages = if file.pages.trim().is_empty() {
                (0..count).collect()
            } else {
                parse_page_range(&file.pages, count)
            };
            let taken = pages.len();
            picks.extend(pages.into_iter().map(|page| Pick {
                file: i,
                page,
                turns: file.turns,
            }));
            let unknown = taken == 0;
            let about = match (unknown, taken == count) {
                (true, _) => crate::i18n::fill("The file has pages 1 to {count}", &[&count]),
                (_, true) => crate::i18n::fill("{count} pages", &[&count]),
                _ => crate::i18n::fill("{taken} of {count} pages", &[&taken, &count]),
            };
            group(ui, "", &about, |ui| {
                row(ui, true, &file.source.name, |ui| {
                    let size = nsm::ButtonSize::Sm;
                    if nsm::icon_button(
                        ui,
                        ("drop", i),
                        IconKind::Close,
                        false,
                        size,
                        crate::i18n::say("Remove"),
                    )
                    .clicked()
                    {
                        drop = Some(i);
                    }
                    if i > 0
                        && last > 1
                        && nsm::icon_button(
                            ui,
                            ("up", i),
                            IconKind::ChevronUp,
                            false,
                            size,
                            crate::i18n::say("Earlier"),
                        )
                        .clicked()
                    {
                        up = Some(i);
                    }
                    let tip =
                        crate::i18n::fill("Turn right (now {}°)", &[&(u32::from(file.turns) * 90)]);
                    if nsm::icon_button(
                        ui,
                        ("turn", i),
                        IconKind::Rotate,
                        file.turns > 0,
                        size,
                        &tip,
                    )
                    .clicked()
                    {
                        file.turns = (file.turns + 1) % 4;
                    }
                    let field = line_edit(&mut file.pages)
                        .hint_text(crate::i18n::say("All pages"))
                        .desired_width(110.0);
                    ui.add(field).tip("For example 1-3, 7");
                });
            });
        }
    }
    if let Some(i) = up {
        s.files.swap(i, i - 1);
    }
    if let Some(i) = drop {
        s.files.remove(i);
    }
    if s.files.len() > 1 {
        group(ui, "", "", |ui| {
            if !s.pile {
                row(
                    ui,
                    true,
                    crate::i18n::say("A bookmark for every file"),
                    |ui| switch(ui, &mut s.marks),
                );
            }
            if s.files.len() == 2 {
                row(
                    ui,
                    s.pile,
                    crate::i18n::say("Front and back sides of a scan"),
                    |ui| switch(ui, &mut s.pile).tip("Takes a page of each file in turn"),
                );
                if s.pile {
                    row(
                        ui,
                        false,
                        crate::i18n::say("Back sides run from last to first"),
                        |ui| {
                            switch(ui, &mut s.backwards)
                                .tip("As when the whole pile was turned over")
                        },
                    );
                }
            }
        });
    }
    let pile = s.pile && s.files.len() == 2;
    if pile {
        let (fronts, backs): (Vec<Pick>, Vec<Pick>) = picks.iter().partition(|p| p.file == 0);
        let order = fronts_and_backs(fronts.len(), backs.len(), s.backwards).into_iter();
        picks = order.map(|(file, i)| [&fronts, &backs][file][i]).collect();
        if fronts.len() != backs.len() {
            let text = crate::i18n::fill(
                "There are {} front and {} back sides. Check that no page is missing.",
                &[&fronts.len(), &backs.len()],
            );
            hint(ui, &text);
        }
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let ctx = ui.ctx().clone();
        let first = s.files.is_empty();
        if action_button(
            ui,
            Some(IconKind::Plus),
            crate::i18n::say("Add files…"),
            first,
        )
        .clicked()
            && let Some(paths) = combine_dialog().pick_files()
        {
            s.add(&ctx, paths);
        }
        let ready = !picks.is_empty() && up.is_none() && drop.is_none();
        if !first
            && ui
                .add_enabled_ui(ready, |ui| {
                    action_button(ui, None, crate::i18n::say("Save as one PDF…"), true)
                })
                .inner
                .clicked()
        {
            let files: Vec<_> = s.files.iter().map(|f| f.source.clone()).collect();
            let marks = s.marks && files.len() > 1 && !pile;
            let name = if files.len() == 1 {
                files[0].name.clone()
            } else {
                "Combined.pdf".to_owned()
            };
            let count = picks.len();
            s.save(&ctx, &name, move || {
                let bytes = pdf_files::assemble(&files, &picks, marks)?;
                Ok((
                    bytes,
                    crate::i18n::fill("Saved {}.", &[&(crate::ui::count_of(count, "page"))]),
                ))
            });
        }
    });
}

/// The file that the others work on. True once there is one.
fn chosen_file(ui: &mut Ui, s: &mut State) -> bool {
    let ctx = ui.ctx().clone();
    let mut choose = false;
    match &s.one {
        Some(one) => group(ui, "", "", |ui| {
            row(ui, true, &one.source.name, |ui| {
                choose = action_button(ui, None, crate::i18n::say("Change…"), false).clicked();
            });
        }),
        None => {
            hint(
                ui,
                crate::i18n::say("Drop a PDF here or choose one. The original stays as it is."),
            );
            ui.add_space(8.0);
            choose = action_button(
                ui,
                Some(IconKind::Folder),
                crate::i18n::say("Choose a PDF…"),
                true,
            )
            .clicked();
        }
    }
    if choose && let Some(path) = pdf_dialog().pick_file() {
        s.add(&ctx, vec![path]);
    }
    s.one.is_some()
}

fn split(ui: &mut Ui, s: &mut State) {
    let Some(one) = &s.one else { return };
    let count = one.source.page_count();
    group(ui, "", "", |ui| {
        row(ui, true, crate::i18n::say("Cut"), |ui| {
            segmented(
                ui,
                &mut s.each,
                &[
                    (true, crate::i18n::say("After every")),
                    (false, crate::i18n::say("Into these parts")),
                ],
            );
        });
        if s.each {
            row(ui, false, crate::i18n::say("Pages in each file"), |ui| {
                ui.add(egui::DragValue::new(&mut s.every).range(1..=count.max(1)));
            });
        } else {
            row(ui, false, crate::i18n::say("Pages"), |ui| {
                ui.add(
                    line_edit(&mut s.ranges)
                        .hint_text("1-3, 4-9")
                        .desired_width(200.0),
                );
            });
        }
    });
    let plan = if s.each {
        Cut::Every(s.every)
    } else {
        Cut::Ranges(s.ranges.clone())
    };
    let parts = pdf_files::cut(count, &plan).len();
    ui.add_space(12.0);
    let label = match parts {
        0 => crate::i18n::say("Save the parts…").to_owned(),
        1 => crate::i18n::say("Save 1 file…").to_owned(),
        n => crate::i18n::fill("Save {n} files…", &[&n]),
    };
    let pressed = ui
        .add_enabled_ui(parts > 0, |ui| action_button(ui, None, &label, true))
        .inner;
    if pressed.clicked()
        && let Some(folder) = rfd::FileDialog::new()
            .set_directory(&one.folder)
            .pick_folder()
    {
        let source = one.source.clone();
        let ctx = ui.ctx().clone();
        s.work(&ctx, move || {
            let saved = pdf_files::split(&source, &plan).and_then(|parts| {
                let n = parts.len();
                for (name, bytes) in parts {
                    let path = free_name(&folder, &name);
                    crate::model::archive::write_file_atomically(&path, &bytes)?;
                }
                Ok(n)
            });
            match saved {
                Ok(n) => Answer::Done(crate::i18n::fill("Saved {n} files.", &[&n]), folder),
                Err(e) => Answer::Failed(e),
            }
        });
    }
}

/// `name` in `folder`, with a number if there is such a file already.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let stem = name.trim_end_matches(".pdf");
    let mut path = folder.join(name);
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = folder.join(format!("{stem} ({n}).pdf"));
    }
    path
}

fn signatures(ui: &mut Ui, one: &Single) {
    for c in &one.signatures {
        let who = if c.signer.is_empty() {
            crate::i18n::say("Unknown signer")
        } else {
            &c.signer
        };
        group(ui, "Signature", c.verdict(), |ui| {
            row(ui, true, who, |ui| {
                ui.label(RichText::new(&c.when).color(text_secondary()))
            });
        });
    }
}

/// Said before a signed file is changed.
const SIGNED: &str =
    "The new file has no valid signature, because it is not the file that was signed.";

fn clean(ui: &mut Ui, s: &mut State) {
    let Some(one) = &s.one else { return };
    group(ui, "In this file", "", |ui| {
        for (i, (label, value)) in one.facts.iter().enumerate() {
            row(ui, i == 0, label, |ui| {
                let text = egui::Label::new(RichText::new(value).color(text_secondary()));
                ui.add(text.truncate()).tip(value);
            });
        }
    });
    signatures(ui, one);
    let warn = if one.signatures.is_empty() {
        ""
    } else {
        SIGNED
    };
    ui.add_space(12.0);
    if !warn.is_empty() {
        hint(ui, warn);
    }
    let button = action_button(
        ui,
        None,
        crate::i18n::say("Save without hidden details…"),
        true,
    );
    let tip =
        crate::i18n::say("Author, programs, dates, names on notes, and camera data in photos");
    if button.tip(tip).clicked() {
        let source = one.source.clone();
        let name = format!("{} (clean).pdf", source.name.trim_end_matches(".pdf"));
        let ctx = ui.ctx().clone();
        s.save(&ctx, &name, move || {
            let (bytes, gone) = pdf_files::clean(&source)?;
            let said = if gone.is_empty() {
                crate::i18n::say("There were no hidden details.").to_owned()
            } else {
                crate::i18n::fill("Removed: {}.", &[&(gone.join("; "))])
            };
            Ok((bytes, said))
        });
    }
}

fn compress(ui: &mut Ui, s: &mut State) {
    let Some(one) = &s.one else { return };
    let source = one.source.clone();
    let before = source.bytes.len();
    let was = (s.squeeze, s.limit);
    let about = match s.squeeze {
        Squeeze::Exact => crate::i18n::say(
            "Everything looks exactly the same. Only doubled and loosely packed data goes.",
        ),
        Squeeze::Fine => {
            crate::i18n::say("For printing. Pictures keep all the detail that paper shows.")
        }
        Squeeze::Middle => {
            crate::i18n::say("For reading and sending. Pictures look the same at normal size.")
        }
        Squeeze::Small => {
            crate::i18n::say("For the smallest mail. Pictures get softer when you zoom in.")
        }
        Squeeze::Fit => {
            crate::i18n::say("Pictures keep as much detail as fits. Text always stays sharp.")
        }
    };
    group(ui, "", about, |ui| {
        row(ui, true, crate::i18n::say("Pictures"), |ui| {
            let choices = [
                (Squeeze::Exact, crate::i18n::say("As they are")),
                (Squeeze::Fine, crate::i18n::say("Fine")),
                (Squeeze::Middle, crate::i18n::say("Medium")),
                (Squeeze::Small, crate::i18n::say("Small")),
                (Squeeze::Fit, crate::i18n::say("Fit a size")),
            ];
            segmented(ui, &mut s.squeeze, &choices);
        });
        if s.squeeze == Squeeze::Fit {
            row(ui, false, crate::i18n::say("At most"), |ui| {
                let size = egui::DragValue::new(&mut s.limit).range(0.05..=2000.0);
                ui.add(size.speed(0.1).max_decimals(2).suffix(" MB"));
            });
        }
        row(ui, false, crate::i18n::say("Size now"), |ui| {
            ui.label(RichText::new(pdf_files::size_label(before)).color(text_secondary()));
        });
        if let Some(new) = &s.smaller {
            row(ui, false, crate::i18n::say("New size"), |ui| {
                let less = before.saturating_sub(new.len()) * 100 / before.max(1);
                let size = pdf_files::size_label(new.len());
                ui.label(
                    RichText::new(crate::i18n::fill(
                        "{size}, {less} % smaller",
                        &[&size, &less],
                    ))
                    .color(text_primary()),
                );
            });
        }
    });
    if was != (s.squeeze, s.limit) {
        s.smaller = None;
    }
    if !one.signatures.is_empty() {
        hint(ui, SIGNED);
    }
    let limit = (s.limit * 1e6) as usize;
    let new = s.smaller.clone();
    if let Some(new) = &new {
        if new.len() == before {
            hint(
                ui,
                crate::i18n::say("The file is already as small as this makes it."),
            );
        } else if s.squeeze == Squeeze::Fit && new.len() > limit {
            hint(
                ui,
                crate::i18n::say("This file does not get smaller than that. Splitting it helps."),
            );
        }
    }
    ui.add_space(12.0);
    let ctx = ui.ctx().clone();
    match new {
        Some(new) if new.len() < before => {
            if action_button(ui, None, crate::i18n::say("Save as…"), true).clicked() {
                let name = format!("{} (small).pdf", source.name.trim_end_matches(".pdf"));
                s.save(&ctx, &name, move || {
                    let size = pdf_files::size_label(new.len());
                    Ok((new.to_vec(), crate::i18n::fill("Saved {size}.", &[&size])))
                });
            }
        }
        Some(_) => {}
        None => {
            if action_button(ui, None, crate::i18n::say("Compress"), true).clicked() {
                let squeeze = s.squeeze;
                s.work(&ctx, move || {
                    Answer::Smaller(match squeeze {
                        Squeeze::Exact => pdf_shrink::shrink(&source, None),
                        Squeeze::Fine => pdf_shrink::shrink(&source, Some(Detail::FINE)),
                        Squeeze::Middle => pdf_shrink::shrink(&source, Some(Detail::MIDDLE)),
                        Squeeze::Small => pdf_shrink::shrink(&source, Some(Detail::SMALL)),
                        Squeeze::Fit => pdf_shrink::shrink_to(&source, limit),
                    })
                });
            }
        }
    }
}

fn sign(ui: &mut Ui, s: &mut State) {
    let Some(one) = &s.one else { return };
    signatures(ui, one);
    let people = s.people.get_or_insert_with(pdf_sign::identities);
    s.person = s.person.min(people.len().saturating_sub(1));
    let mut problem = None;
    let note = people.get(s.person).map(|p| {
        if p.self_made() {
            crate::i18n::say(
                "Made on this computer: it proves that the file was not changed since, but nobody \
             else confirms the name. Your private key stays with Windows.",
            )
        } else {
            crate::i18n::say("Your private key stays with Windows.")
        }
    });
    group(
        ui,
        "Sign as",
        note.unwrap_or(crate::i18n::say(
            "A signature needs a certificate. Windows can make one.",
        )),
        |ui| {
            if let Some(now) = people.get(s.person) {
                row(ui, true, crate::i18n::say("Certificate"), |ui| {
                    let names: Vec<String> = people
                        .iter()
                        .map(|p| crate::i18n::fill("{} (until {})", &[&p.name, &p.until]))
                        .collect();
                    let items: Vec<(usize, &str)> = names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (i, n.as_str()))
                        .collect();
                    dropdown_sized(ui, "sign_as", &now.name, &mut s.person, &items, 240.0)
                });
            }
            row(
                ui,
                people.is_empty(),
                crate::i18n::say("New certificate"),
                |ui| {
                    let ready = !s.new_name.trim().is_empty();
                    if ui
                        .add_enabled_ui(ready, |ui| {
                            action_button(ui, None, crate::i18n::say("Make"), false)
                        })
                        .inner
                        .clicked()
                    {
                        match pdf_sign::create_identity(&s.new_name) {
                            Ok(_) => {
                                let new = s.new_name.trim();
                                *people = pdf_sign::identities();
                                s.person = people.iter().position(|p| p.name == new).unwrap_or(0);
                                s.new_name.clear();
                            }
                            Err(e) => problem = Some(crate::i18n::heard(&e).into_owned()),
                        }
                    }
                    ui.add(
                        line_edit(&mut s.new_name)
                            .hint_text(crate::i18n::say("Your name"))
                            .desired_width(200.0),
                    );
                },
            );
            row(
                ui,
                false,
                crate::i18n::say("From a .pfx or .p12 file"),
                |ui| {
                    if action_button(ui, None, crate::i18n::say("Choose…"), false).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter(crate::i18n::say("Certificate"), &["pfx", "p12"])
                            .pick_file()
                    {
                        let made = std::fs::metadata(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|meta| {
                                if meta.len() > (16 << 20) {
                                    return Err("The certificate file is too large".to_owned());
                                }
                                std::fs::read(&path).map_err(|e| e.to_string())
                            })
                            .and_then(|file| pdf_sign::import_identity(&file, &s.password));
                        s.password.clear();
                        match made {
                            Ok(new) => {
                                *people = pdf_sign::identities();
                                s.person = people.iter().position(|p| *p == new).unwrap_or(0);
                            }
                            Err(e) => problem = Some(crate::i18n::heard(&e).into_owned()),
                        }
                    }
                    ui.add(
                        line_edit(&mut s.password)
                            .password(true)
                            .hint_text(crate::i18n::say("Its password"))
                            .desired_width(140.0),
                    );
                },
            );
        },
    );
    group(ui, "Signature", "", |ui| {
        row(
            ui,
            true,
            crate::i18n::say("Show it on the last page"),
            |ui| switch(ui, &mut s.options.visible),
        );
        row(ui, false, crate::i18n::say("Reason"), |ui| {
            ui.add(
                line_edit(&mut s.options.reason)
                    .hint_text(crate::i18n::say("Optional"))
                    .desired_width(240.0),
            );
        });
        row(ui, false, crate::i18n::say("Place"), |ui| {
            ui.add(
                line_edit(&mut s.options.place)
                    .hint_text(crate::i18n::say("Optional"))
                    .desired_width(240.0),
            );
        });
    });
    ui.add_space(12.0);
    let person = people.get(s.person).cloned();
    if let Some(e) = problem {
        s.problem = e;
        return;
    }
    let pressed = ui.add_enabled_ui(person.is_some(), |ui| {
        action_button(
            ui,
            Some(IconKind::Pen),
            crate::i18n::say("Sign and save…"),
            true,
        )
    });
    if pressed.inner.clicked()
        && let Some(person) = person
    {
        let source = one.source.clone();
        let options = s.options.clone();
        let name = format!("{} (signed).pdf", source.name.trim_end_matches(".pdf"));
        let ctx = ui.ctx().clone();
        s.save(&ctx, &name, move || {
            let signed = pdf_sign::sign(&source.bytes, &person, &options, chrono::Local::now())?;
            let check = pdf_sign::check(&signed)?;
            if !check.last().is_some_and(|c| c.intact) {
                return Err(crate::i18n::say(
                    "The signature did not pass the check, so nothing was saved",
                )
                .to_owned());
            }
            Ok((signed, crate::i18n::fill("Signed as {}.", &[&person.name])))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_written_over() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(free_name(dir.path(), "a.pdf"), dir.path().join("a.pdf"));
        std::fs::write(dir.path().join("a.pdf"), "").unwrap();
        std::fs::write(dir.path().join("a (2).pdf"), "").unwrap();
        assert_eq!(free_name(dir.path(), "a.pdf"), dir.path().join("a (3).pdf"));
    }
}
