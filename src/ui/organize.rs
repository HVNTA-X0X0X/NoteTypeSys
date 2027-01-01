//! The sheets for keeping order: many names at once, tags, smart folders, twins, page templates and
//! Knowledge as a website.

use std::sync::mpsc::{Receiver, channel};

use chrono::{Local, Utc};
use egui::{RichText, Ui};
use uuid::Uuid;

use super::library_pick::{Item, Target};
use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::*;
use super::widgets::{action_button, check_row_value, dropdown_sized, group, row, sheet, switch};
use crate::engine::knowledge_standalone::{KnowledgeNote, KnowledgeSection, Page};
use crate::engine::organize::{self as engine, Facts, Renaming, SmartFolder, Sort};
use crate::engine::site::Site;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Tags,
    Twins,
    SmartFolder,
    PageFromTemplate,
    Publish,
}

enum Open {
    Rename(Vec<Item>, Renaming),
    Tags {
        search: String,
        editing: Option<(String, String)>,
    },
    Smart(SmartFolder, String, bool),
    Twins(Option<Receiver<Vec<Vec<Uuid>>>>, Vec<Vec<Uuid>>),
    Template {
        title: String,
        chosen: Option<Uuid>,
    },
    Publish {
        name: String,
        folders: Vec<String>,
        problem: String,
    },
}

#[derive(Default)]
pub struct Organize {
    open: Option<Open>,
    /// The smart folder that is shown.
    pub smart: Option<Uuid>,
}

pub fn rename(app: &mut NoteSysApp, items: Vec<Item>) {
    let start = Renaming {
        first: 1,
        ..Default::default()
    };
    app.organize.open = Some(Open::Rename(items, start));
}

pub fn edit_smart(app: &mut NoteSysApp, folder: SmartFolder) {
    let tags = folder.tags.join(", ");
    app.organize.open = Some(Open::Smart(folder, tags, false));
}

pub fn ask(ctx: &egui::Context, app: &mut NoteSysApp, what: Ask) {
    app.organize.open = Some(match what {
        Ask::Tags => Open::Tags {
            search: String::new(),
            editing: None,
        },
        Ask::SmartFolder => Open::Smart(
            SmartFolder {
                id: Uuid::new_v4(),
                ..Default::default()
            },
            String::new(),
            true,
        ),
        Ask::Twins => {
            let books = app.library.notebooks.clone();
            let (to, from) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let found = engine::twins(&books, |b| {
                    engine::print_of(&crate::model::archive::notebook_archive_path(b.id))
                });
                let _ = to.send(found);
                ctx.request_repaint();
            });
            Open::Twins(Some(from), Vec::new())
        }
        Ask::PageFromTemplate => Open::Template {
            title: String::new(),
            chosen: None,
        },
        Ask::Publish => Open::Publish {
            name: crate::i18n::say("My Notes").into(),
            folders: folders(&app.knowledge_space.notes),
            problem: String::new(),
        },
    });
}

fn folders(notes: &[Page]) -> Vec<String> {
    let live = notes.iter().filter(|n| !n.trashed);
    let mut all: Vec<String> = live.map(|n| n.folder.trim().to_owned()).collect();
    all.sort_by_key(|f| f.to_lowercase());
    all.dedup();
    all
}

/// Changes a tag in documents and pages.
fn retag(app: &mut NoteSysApp, old: &str, new: Option<&str>) -> usize {
    let mut n = 0;
    let mut closed = Vec::new();
    for b in &mut app.library.notebooks {
        if engine::retag(&mut b.tags, old, new) {
            n += 1;
            closed.push(b.id);
        }
    }
    for d in &mut app.open_docs {
        if engine::retag(&mut d.notebook.tags, old, new) {
            d.dirty = true;
        }
        closed.retain(|id| *id != d.notebook.id);
    }
    // The tags are in the files too, which are read when the library is made anew.
    let (was, own) = (old.to_owned(), new.map(str::to_owned));
    let held = crate::model::places::hold();
    std::thread::spawn(move || {
        let _held = held;
        for id in closed {
            let path = crate::model::archive::notebook_archive_path(id);
            if let Ok((mut book, assets)) = crate::model::archive::load_notes_archive(&path)
                && engine::retag(&mut book.tags, &was, own.as_deref())
                && let Err(e) = crate::model::archive::save_notes_archive(&path, &book, &assets)
            {
                log_info!("tags", "not written: {e}");
            }
        }
    });
    for note in &mut app.knowledge_space.notes {
        // Pages without the tag are left shared with a running save.
        if engine::carries_tag(note, old, new) {
            n += usize::from(engine::retag_note(note, old, new));
        }
    }
    app.knowledge_space.dirty = true;
    app.persist_library();
    n
}

fn set_title(app: &mut NoteSysApp, item: Item, name: String) {
    match item {
        Item::Folder(id) => {
            if let Some(f) = app.library.folders.iter_mut().find(|f| f.id == id) {
                f.name = name;
            }
        }
        Item::Note(id) => {
            if let Some(d) = app.open_docs.iter_mut().find(|d| d.notebook.id == id) {
                d.notebook.title.clone_from(&name);
                d.dirty = true;
            }
            if let Some(n) = app.library.notebooks.iter_mut().find(|n| n.id == id) {
                n.title = name;
            }
        }
    }
}

fn title_of(app: &NoteSysApp, item: Item) -> Option<(String, chrono::DateTime<Utc>)> {
    match item {
        Item::Folder(id) => {
            let f = app.library.folders.iter().find(|f| f.id == id)?;
            Some((f.name.clone(), f.modified_at))
        }
        Item::Note(id) => {
            let n = app.library.notebooks.iter().find(|n| n.id == id)?;
            Some((n.title.clone(), n.modified_at))
        }
    }
}

fn field(ui: &mut Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(line_edit(text).hint_text(hint).desired_width(260.0))
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(text_muted()));
}

static SCANNED: std::sync::Mutex<Vec<Result<std::path::PathBuf, String>>> =
    std::sync::Mutex::new(Vec::new());

/// Shows the scan window of Windows and makes a notebook from the page.
pub fn scan(ctx: &egui::Context, app: &mut NoteSysApp) {
    let name = crate::i18n::fill(
        "Scan {}.jpg",
        &[&(Local::now().format("%Y-%m-%d %H-%M-%S"))],
    );
    let file = std::env::temp_dir().join(name);
    let ctx = ctx.clone();
    app.notify("Looking for a scanner\u{2026}");
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt as _;
        const NO_WINDOW: u32 = 0x0800_0000;
        // The path goes in as a variable, so nothing in it can be a command.
        let script = "$ErrorActionPreference='Stop'; $d=New-Object -ComObject WIA.CommonDialog; \
            $i=$d.ShowAcquireImage(1,0,0,'{B96B3CAE-0728-11D3-9D7B-0000F81EF32E}',$false,$true,$false); \
            if($i){$i.SaveFile($env:NOTESYS_SCAN)}";
        let done = std::process::Command::new(crate::guard::powershell())
            .args(["-NoProfile", "-STA", "-Command", script])
            .env("NOTESYS_SCAN", &file)
            .creation_flags(NO_WINDOW)
            .output();
        let result = match done {
            _ if file.exists() => Ok(file),
            Ok(o) if o.status.success() => return,
            Ok(_) => Err(crate::i18n::say(
                "Windows found no scanner. Is it switched on and connected?",
            )
            .to_owned()),
            Err(e) => Err(crate::i18n::fill(
                "The scanner could not be asked: {e}",
                &[&e],
            )),
        };
        if let Ok(mut all) = SCANNED.lock() {
            all.push(result);
        }
        ctx.request_repaint();
    });
}

/// Mails and notes from Evernote become pages of Knowledge.
pub fn bring_in(app: &mut NoteSysApp, path: &std::path::Path) -> Result<(), String> {
    use crate::engine::{knowledge_blocks as files, knowledge_vault, mail_import};
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    let mail = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("eml"));
    let all = if mail {
        vec![mail_import::mail(&raw)]
    } else {
        mail_import::evernote(&String::from_utf8_lossy(&raw))?
    };
    let count = all.len();
    let ks = &mut app.knowledge_space;
    for one in all {
        let mut text = one.markdown;
        // From the last one, because 1 is also the beginning of 12.
        for (i, (name, bytes)) in one.files.iter().enumerate().rev() {
            let kept = files::store_bytes(name, bytes).map_err(|e| e.to_string())?;
            let link = format!("{}{kept}", files::LINK_DIR);
            text = text.replace(&format!("{}{i}", mail_import::FILE), &link);
        }
        let id = knowledge_vault::add_markdown_page(ks, "", &text, None);
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == id) {
            n.title = one.title;
            n.folder = if mail {
                crate::i18n::say("Mail")
            } else {
                "Evernote"
            }
            .into();
            n.tags = one.tags;
            n.properties.extend(one.properties);
            if let Some(made) = one.created {
                (n.created_at, n.updated_at) = (made, made);
            }
        }
        ks.active_note_id = Some(id);
    }
    ks.active_section = KnowledgeSection::Notes;
    ks.dirty = true;
    app.screen = AppScreen::Library;
    app.library_ui.section = LibrarySection::Knowledge;
    app.notify(crate::i18n::fill(
        "{} added to Knowledge",
        &[&(super::count_of(count, "page"))],
    ));
    Ok(())
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let scanned = SCANNED.lock().map(|mut s| std::mem::take(&mut *s));
    for one in scanned.unwrap_or_default() {
        match one {
            Ok(path) => {
                let had = app.library.notebooks.len();
                app.import_file_from_path(path.clone());
                // It is in the library now, so nothing of it stays in the temporary folder.
                if app.library.notebooks.len() > had {
                    let _ = std::fs::remove_file(path);
                }
            }
            Err(e) => app.notify(e),
        }
    }
    let Some(mut open) = app.organize.open.take() else {
        return;
    };
    let stays = match &mut open {
        Open::Rename(items, how) => rename_sheet(ctx, app, items, how),
        Open::Tags { search, editing } => tags_sheet(ctx, app, search, editing),
        Open::Smart(folder, tags, fresh) => smart_sheet(ctx, app, folder, tags, *fresh),
        Open::Twins(coming, found) => {
            if let Some(all) = coming.as_ref().and_then(|c| c.try_recv().ok()) {
                *found = all;
                *coming = None;
            }
            twins_sheet(ctx, app, coming.is_some(), found)
        }
        Open::Template { title, chosen } => template_sheet(ctx, app, title, chosen),
        Open::Publish {
            name,
            folders,
            problem,
        } => publish_sheet(ctx, app, name, folders, problem),
    };
    if stays && app.organize.open.is_none() {
        app.organize.open = Some(open);
    }
}

fn rename_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    items: &[Item],
    how: &mut Renaming,
) -> bool {
    let names: Vec<_> = items.iter().filter_map(|i| title_of(app, *i)).collect();
    let new: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, (old, day))| how.name(old, i, *day))
        .collect();
    let title = crate::i18n::fill("Rename {} items", &[&items.len()]);
    let out = sheet(ctx, "rename_many", &title, "Rename", 520.0, 620.0, |ui| {
        group(ui, "Replace", "", |ui| {
            row(ui, true, crate::i18n::say("Find"), |ui| {
                field(ui, &mut how.find, crate::i18n::say("Scan"))
            });
            row(ui, false, crate::i18n::say("Replace with"), |ui| {
                field(ui, &mut how.replace, crate::i18n::say("Biology"))
            });
        });
        let about = crate::i18n::say(
            "{name} is the old name, {n}, {nn} and {nnn} count, {date} is the last change.",
        );
        group(ui, "Or a new name", about, |ui| {
            row(ui, true, crate::i18n::say("Name"), |ui| {
                field(
                    ui,
                    &mut how.pattern,
                    crate::i18n::say("{date} Lecture {nn}"),
                )
            });
            row(ui, false, crate::i18n::say("Count from"), |ui| {
                ui.add(egui::DragValue::new(&mut how.first).range(0..=9999));
            });
        });
        group(ui, "Result", "", |ui| {
            for (i, name) in new.iter().take(8).enumerate() {
                row(ui, i == 0, name, |ui| {
                    if *name != names[i].0 {
                        super::widgets::value(ui, &names[i].0);
                    }
                });
            }
        });
        if new.len() > 8 {
            quiet(ui, &crate::i18n::fill("and {} more", &[&(new.len() - 8)]));
        }
    });
    if out.done {
        let changed = names.iter().zip(&new).filter(|(a, b)| a.0 != **b).count();
        for (item, name) in items.iter().zip(new) {
            set_title(app, *item, name);
        }
        app.persist_library();
        app.notify(crate::i18n::fill(
            "{} renamed",
            &[&(super::count_of(changed, "item"))],
        ));
    }
    !(out.done || out.cancel)
}

fn tags_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    search: &mut String,
    editing: &mut Option<(String, String)>,
) -> bool {
    let all = engine::tags(&app.library.notebooks, &app.knowledge_space.notes);
    let mut change: Option<(String, Option<String>)> = None;
    let mut find = None;
    let out = sheet(ctx, "tag_manager", "Tags", "Done", 520.0, 640.0, |ui| {
        ui.add(
            line_edit(search)
                .hint_text(crate::i18n::say("Search tags"))
                .desired_width(f32::INFINITY),
        );
        let low = search.to_lowercase();
        let about = crate::i18n::say("A new name that is already a tag puts both together.");
        group(ui, "In documents and pages", about, |ui| {
            let mut first = true;
            for (tag, n) in all.iter().filter(|t| t.0.to_lowercase().contains(&low)) {
                if let Some((old, new)) = editing.as_mut().filter(|e| e.0 == *tag) {
                    let mut end = false;
                    row(ui, first, &format!("#{old}"), |ui| {
                        if action_button(ui, None, crate::i18n::say("Rename"), true).clicked() {
                            end = true;
                        }
                        let te = ui.add(line_edit(new).desired_width(180.0));
                        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            end = true;
                        }
                    });
                    if end {
                        change = Some((old.clone(), Some(engine::tag_name(new))));
                    }
                } else {
                    row(ui, first, &format!("#{tag}"), |ui| {
                        if action_button(ui, None, crate::i18n::say("Remove"), false).clicked() {
                            change = Some((tag.clone(), None));
                        }
                        if action_button(ui, None, crate::i18n::say("Rename"), false).clicked() {
                            *editing = Some((tag.clone(), tag.clone()));
                        }
                        if action_button(ui, None, crate::i18n::say("Smart folder"), false)
                            .clicked()
                        {
                            find = Some(tag.clone());
                        }
                        super::widgets::value(ui, &n.to_string());
                    });
                }
                first = false;
            }
            if first {
                ui.add_space(12.0);
                quiet(
                    ui,
                    crate::i18n::say("No tags. Write #tag in a page, or add one to a document."),
                );
                ui.add_space(12.0);
            }
        });
    });
    if let Some((old, new)) = change
        && new.as_deref() != Some("")
    {
        let n = retag(app, &old, new.as_deref());
        *editing = None;
        let what = super::count_of(n, "item");
        app.notify(match new {
            Some(new) => crate::i18n::fill("#{old} is now #{new} in {what}", &[&old, &new, &what]),
            None => crate::i18n::fill("#{old} removed from {what}", &[&old, &what]),
        });
    }
    if let Some(tag) = find {
        let folder = SmartFolder {
            id: Uuid::new_v4(),
            name: tag.clone(),
            tags: vec![tag],
            ..Default::default()
        };
        edit_smart(app, folder);
    }
    !(out.done || out.cancel)
}

const AGE: [(u32, &str); 5] = [
    (0, "Any time"),
    (1, "Today"),
    (7, "Last 7 days"),
    (30, "Last 30 days"),
    (365, "Last year"),
];
const SORTS: [(Sort, &str); 4] = [
    (Sort::Any, "Everything"),
    (Sort::Notebooks, "Notebooks"),
    (Sort::Pdfs, "PDFs"),
    (Sort::Texts, "Text documents"),
];

fn smart_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    folder: &mut SmartFolder,
    tags: &mut String,
    fresh: bool,
) -> bool {
    folder.tags = tags
        .split(',')
        .map(engine::tag_name)
        .filter(|t| !t.is_empty())
        .collect();
    let now = Utc::now();
    let holds = app
        .library
        .notebooks
        .iter()
        .filter(|n| folder.holds(n, now));
    let count = holds.count();
    let known = app.library.smart_folders.iter().any(|f| f.id == folder.id);
    let mut remove = false;
    let title = if fresh {
        crate::i18n::say("New smart folder")
    } else {
        crate::i18n::say("Smart folder")
    };
    let out = sheet(ctx, "smart_folder", title, "Save", 480.0, 560.0, |ui| {
        let about =
            crate::i18n::say("It fills itself with every document that fits, wherever that is.");
        group(ui, "", about, |ui| {
            row(ui, true, crate::i18n::say("Name"), |ui| {
                field(ui, &mut folder.name, crate::i18n::say("Exams"))
            });
            row(ui, false, crate::i18n::say("Words"), |ui| {
                field(
                    ui,
                    &mut folder.words,
                    crate::i18n::say("in the name or text"),
                )
            });
            row(ui, false, crate::i18n::say("Tags"), |ui| {
                field(ui, tags, crate::i18n::say("biology, chemistry"))
            });
            row(ui, false, crate::i18n::say("Kind"), |ui| {
                let now = SORTS
                    .iter()
                    .find(|s| s.0 == folder.sort)
                    .map_or("", |s| crate::i18n::say(s.1));
                dropdown_sized(ui, "smart_kind", now, &mut folder.sort, &SORTS, 160.0);
            });
            row(ui, false, crate::i18n::say("Changed"), |ui| {
                let now = AGE
                    .iter()
                    .find(|s| s.0 == folder.days)
                    .map_or("", |s| crate::i18n::say(s.1));
                dropdown_sized(ui, "smart_age", now, &mut folder.days, &AGE, 160.0);
            });
            row(ui, false, crate::i18n::say("Favorites only"), |ui| {
                switch(ui, &mut folder.starred);
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            quiet(
                ui,
                &crate::i18n::fill("{} now", &[&(super::count_of(count, "document"))]),
            );
            if known {
                remove = action_button(ui, None, crate::i18n::say("Delete smart folder"), false)
                    .clicked();
            }
        });
    });
    if remove {
        app.library.smart_folders.retain(|f| f.id != folder.id);
        if app.organize.smart == Some(folder.id) {
            app.organize.smart = None;
        }
        app.persist_library();
        return false;
    }
    if out.done {
        if folder.name.trim().is_empty() {
            folder.name = crate::i18n::say("Smart folder").into();
        }
        let list = &mut app.library.smart_folders;
        match list.iter_mut().find(|f| f.id == folder.id) {
            Some(f) => f.clone_from(folder),
            None => list.push(folder.clone()),
        }
        show_smart(app, folder.id);
        app.persist_library();
    }
    !(out.done || out.cancel)
}

pub fn show_smart(app: &mut NoteSysApp, id: Uuid) {
    app.organize.smart = Some(id);
    app.screen = AppScreen::Library;
    app.library_ui.section = LibrarySection::Documents;
    app.library_ui.search.clear();
}

fn twins_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    waiting: bool,
    found: &mut Vec<Vec<Uuid>>,
) -> bool {
    let mut open = None;
    let mut gone: Vec<Uuid> = Vec::new();
    let out = sheet(ctx, "twins", "Duplicates", "Done", 520.0, 620.0, |ui| {
        if waiting {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.add(egui::Spinner::new());
                quiet(ui, crate::i18n::say("Comparing the documents\u{2026}"));
            });
            ui.add_space(24.0);
            return;
        }
        if found.is_empty() {
            quiet(ui, crate::i18n::say("Nothing here is there twice."));
            return;
        }
        quiet(
            ui,
            crate::i18n::say("These have the same content. The first of each is the newest."),
        );
        for one in found.iter() {
            group(ui, "", "", |ui| {
                for (i, id) in one.iter().enumerate() {
                    let Some(n) = app.library.notebooks.iter().find(|n| n.id == *id) else {
                        continue;
                    };
                    let folder = app
                        .library
                        .folders
                        .iter()
                        .find(|f| Some(f.id) == n.folder_id);
                    let place = folder.map_or(crate::i18n::say("Documents"), |f| f.name.as_str());
                    row(ui, i == 0, &n.title, |ui| {
                        if i > 0
                            && action_button(ui, None, crate::i18n::say("Move to Trash"), false)
                                .clicked()
                        {
                            gone.push(*id);
                        }
                        if action_button(ui, None, crate::i18n::say("Open"), false).clicked() {
                            open = Some(*id);
                        }
                        super::widgets::value(ui, place);
                    });
                }
            });
        }
        ui.add_space(12.0);
        if action_button(
            ui,
            None,
            crate::i18n::say("Keep the newest, move the others to the Trash"),
            true,
        )
        .clicked()
        {
            gone.extend(found.iter().flat_map(|g| g.iter().skip(1)));
        }
    });
    if !gone.is_empty() {
        let items: Vec<_> = gone.iter().map(|id| Item::Note(*id)).collect();
        super::library_pick::put(app, &items, Target::Trash);
        for g in found.iter_mut() {
            g.retain(|id| !gone.contains(id));
        }
        found.retain(|g| g.len() > 1);
    }
    if let Some(id) = open {
        app.open_notebook_by_id(id, None);
        return false;
    }
    !(out.done || out.cancel)
}

/// Fills in a template with what is known now.
pub fn page_from(app: &NoteSysApp, template: &KnowledgeNote, title: &str) -> KnowledgeNote {
    let now = Local::now().naive_local();
    let school = &app.school.data;
    let lesson = school.lesson_at(now).filter(|l| l.1 <= 10).map(|l| l.0);
    let subject = lesson.and_then(|l| school.subject(l.subject));
    let account = crate::model::account::Account::load();
    let facts = Facts {
        title,
        now,
        lesson: [
            subject.map_or("", |s| &s.name),
            lesson.map_or("", |l| &l.room),
            subject.map_or("", |s| &s.teacher),
        ],
        author: account.as_ref().map_or("", |a| &a.name),
    };
    engine::page_from(template, title, &facts)
}

fn template_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    title: &mut String,
    chosen: &mut Option<Uuid>,
) -> bool {
    let notes = &app.knowledge_space.notes;
    let list: Vec<_> = notes
        .iter()
        .filter(|n| engine::is_template(n))
        .map(|n| (n.id, n.title.clone()))
        .collect();
    if chosen.is_none() {
        *chosen = list.first().map(|t| t.0);
    }
    let out = sheet(
        ctx,
        "own_templates",
        "Page from a template",
        "Create",
        480.0,
        560.0,
        |ui| {
            if list.is_empty() {
                quiet(
                    ui,
                    crate::i18n::say(
                        "Give a page the tag #template, or put it in a folder called Templates. It is then offered here.",
                    ),
                );
            }
            group(ui, "", "", |ui| {
                row(ui, true, crate::i18n::say("Title"), |ui| {
                    field(ui, title, crate::i18n::say("Untitled"))
                });
            });
            group(
                ui,
                "Template",
                "In a template, {{date}}, {{time}}, {{title}}, {{week}}, {{weekday}}, {{subject}}, {{room}}, {{teacher}} and {{author}} fill themselves in. {{date:DD.MM.YYYY}} and {{date+7}} work too.",
                |ui| {
                    for (i, (id, name)) in list.iter().enumerate() {
                        if check_row_value(ui, i == 0, name, "", *chosen == Some(*id)) {
                            *chosen = Some(*id);
                        }
                    }
                },
            );
        },
    );
    if out.done
        && let Some(t) = chosen.and_then(|id| app.knowledge_space.notes.iter().find(|n| n.id == id))
    {
        let name = title.trim();
        let name = if name.is_empty() {
            crate::i18n::say("Untitled")
        } else {
            name
        };
        let page = page_from(app, t, name);
        let id = page.id;
        let ks = &mut app.knowledge_space;
        ks.notes.push(page.into());
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.record_recent_note(id);
        ks.dirty = true;
        app.screen = AppScreen::Library;
        app.library_ui.section = LibrarySection::Knowledge;
    }
    !(out.done || out.cancel)
}

/// The style sheet of the user for Knowledge, which the website gets too.
pub fn style_file() -> std::path::PathBuf {
    crate::model::archive::app_data_dir().join("knowledge.css")
}

fn publish_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    name: &mut String,
    chosen: &mut Vec<String>,
    problem: &mut String,
) -> bool {
    let all = folders(&app.knowledge_space.notes);
    let count = |f: &String| {
        let notes = app.knowledge_space.notes.iter();
        notes.filter(|n| !n.trashed && n.folder.trim() == f).count()
    };
    let out = sheet(
        ctx,
        "publish",
        "Knowledge as a website",
        "Save website\u{2026}",
        520.0,
        640.0,
        |ui| {
            group(ui, "", "", |ui| {
                row(ui, true, crate::i18n::say("Name"), |ui| {
                    field(ui, name, crate::i18n::say("My Notes"))
                });
            });
            let about = crate::i18n::say(
                "Only the pages of these folders are in the website. Links to other pages are shown as plain text.",
            );
            group(ui, "Folders", about, |ui| {
                for (i, f) in all.iter().enumerate() {
                    let label = if f.is_empty() {
                        crate::i18n::say("Without a folder")
                    } else {
                        f
                    };
                    let on = chosen.contains(f);
                    if check_row_value(ui, i == 0, label, &count(f).to_string(), on) {
                        if on {
                            chosen.retain(|c| c != f);
                        } else {
                            chosen.push(f.clone());
                        }
                    }
                }
            });
            ui.add_space(8.0);
            quiet(
                ui,
                crate::i18n::say(
                    "You get a folder with finished pages and a search. Put it on GitHub Pages, Netlify or any web space. Nothing is uploaded by NoteTypeSys.",
                ),
            );
            if !problem.is_empty() {
                ui.label(RichText::new(&*problem).color(ACCENT_DANGER));
            }
        },
    );
    if out.done
        && let Some(dir) = rfd::FileDialog::new().pick_folder()
    {
        let notes = app.knowledge_space.notes.iter();
        let chosen_pages = notes.filter(|n| chosen.iter().any(|c| c == n.folder.trim()));
        let site = Site::new(chosen_pages.map(|n| &**n));
        let own = std::fs::read_to_string(style_file()).unwrap_or_default();
        let stored = crate::engine::knowledge_blocks::stored_file;
        match site.write(name.trim(), &dir, &own, stored) {
            Ok(made) => {
                let pages = super::count_of(made.pages, "page");
                app.notify(crate::i18n::fill(
                    "Website with {pages} and {} saved to {}",
                    &[
                        &pages,
                        &(super::count_of(made.pictures, "file")),
                        &dir.display(),
                    ],
                ));
                super::storage_page::show_folder(&made.start);
                return false;
            }
            Err(e) => *problem = crate::i18n::heard(&e).into_owned(),
        }
    }
    !out.cancel
}

/// The smart folders in the sidebar.
pub fn sidebar(ui: &mut Ui, app: &mut NoteSysApp) {
    let list: Vec<_> = app
        .library
        .smart_folders
        .iter()
        .map(|f| (f.id, f.name.clone()))
        .collect();
    let now = Utc::now();
    for (id, name) in list {
        let active =
            app.organize.smart == Some(id) && app.library_ui.section == LibrarySection::Documents;
        let count = app
            .library
            .smart_folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| {
                let books = app.library.notebooks.iter();
                books.filter(|n| f.holds(n, now)).count()
            });
        let icon = super::icons::IconKind::Sparkles;
        let resp = super::nsm::nav_item(ui, ("smart", id), icon, &name, active, count);
        if resp.clicked() {
            show_smart(app, id);
        }
        super::widgets::clean_context_menu(&resp, ("smart_menu", id), |ui| {
            if super::widgets::cmd_row_svg(ui, "text-box", "Edit\u{2026}", false).clicked() {
                if let Some(f) = app.library.smart_folders.iter().find(|f| f.id == id) {
                    let f = f.clone();
                    edit_smart(app, f);
                }
                ui.close();
            }
            if super::widgets::cmd_row_svg(ui, "trash", "Delete", true).clicked() {
                app.library.smart_folders.retain(|f| f.id != id);
                app.organize.smart = app.organize.smart.filter(|s| *s != id);
                app.persist_library();
                ui.close();
            }
        });
        ui.add_space(4.0);
    }
}
