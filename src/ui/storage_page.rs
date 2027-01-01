//! Settings: where everything is kept, and new versions of the app.

use crate::ui::spoken::Tip as _;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};

use egui::{Context, RichText, Ui};

use super::state::NoteSysApp;
use super::theme::{ACCENT_DANGER, FONT_ROW, accent_color, text_muted, text_primary};
use super::widgets::{action_button, group, row, sheet, switch, value};
use crate::engine::job_pool::JobPool;
use crate::engine::updater::{self, Newer};
use crate::model::{archive, storage};

#[derive(Default)]
struct State {
    plan: Option<(storage::Plan, bool)>,
    /// PDF and Word copies in the new folder.
    copies: bool,
    moving: Option<storage::Moving>,
    trouble: Option<String>,
    update: Update,
}

#[derive(Default)]
enum Update {
    #[default]
    Nothing,
    Looking(Receiver<Result<Option<Newer>, String>>),
    Newest,
    There(Newer),
    Fetching(Newer, Arc<AtomicU64>, Receiver<Result<PathBuf, String>>),
    Trouble(String),
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

const COPIES: &str = "Notebooks and whiteboards as PDF, text documents as Word files, always up to date, for every other app and for the search of Windows. If you change a Word copy, the changes come into your document. Locked notebooks have no copy.";

fn said(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.5).color(text_muted()));
}

/// Asks for a folder and shows what will happen.
pub fn choose() {
    let Some(picked) = rfd::FileDialog::new()
        .set_title(crate::i18n::say(
            "Choose the folder for everything in NoteTypeSys",
        ))
        .pick_folder()
    else {
        return;
    };
    STATE.with_borrow_mut(|s| match storage::plan(&picked, &archive::app_data_dir()) {
        Ok(plan) => {
            let vault = plan.vault;
            (s.plan, s.trouble) = (Some((plan, vault)), None);
            // Who chooses a folder wants to find something in it.
            s.copies = true;
        }
        Err(e) => s.trouble = Some(e),
    });
}

/// The rows in the settings.
pub fn rows(ui: &mut Ui, app: &mut NoteSysApp) {
    let dir = archive::app_data_dir();
    let fixed = storage::fixed().is_some();
    let about = match fixed {
        true if storage::portable().is_some() => crate::i18n::say(
            "This is a portable copy: everything is kept in the Data folder beside the program.",
        ),
        true => crate::i18n::say(
            "The variable NOTESYS_DATA_DIR of this computer sets this folder, so it cannot be changed here.",
        ),
        false => crate::i18n::say(
            "One folder for everything: notebooks, drawings, PDFs, text documents, Knowledge, your profile. It can be in an Obsidian vault or in the folder of a cloud app.",
        ),
    };
    let mut about = about.to_owned();
    if app.copies.is_on() {
        about = format!("{about}\n{}", crate::i18n::say(COPIES));
    }
    group(ui, "Where everything is kept", &about, |ui| {
        row(ui, true, crate::i18n::say("Folder for everything"), |ui| {
            if !fixed && action_button(ui, None, crate::i18n::say("Change\u{2026}"), true).clicked()
            {
                choose();
            }
            if action_button(ui, None, crate::i18n::say("Show"), false).clicked() {
                show_folder(&dir);
            }
            value(ui, &dir.display().to_string());
        });
        let mut copies = app.copies.is_on();
        row(
            ui,
            false,
            crate::i18n::say("A PDF or Word copy next to every notebook"),
            |ui| switch(ui, &mut copies),
        );
        app.copies.set(copies);
        let before = storage::record().and_then(|r| r.before);
        if let Some(old) = before.filter(|o| !fixed && o.is_dir()) {
            row(
                ui,
                false,
                crate::i18n::say("The old folder is still there"),
                |ui| {
                    let bin =
                        action_button(ui, None, crate::i18n::say("To the Recycle Bin"), false);
                    if bin.tip(old.display().to_string()).clicked() {
                        match storage::drop_before() {
                            Ok(()) => app.notify("The old folder is in the Recycle Bin"),
                            Err(e) => app.notify(e),
                        }
                    }
                    if action_button(ui, None, crate::i18n::say("Show"), false).clicked() {
                        show_folder(&old);
                    }
                },
            );
        }
    });
    let trouble = STATE.with_borrow(|s| s.plan.is_none().then(|| s.trouble.clone()).flatten());
    if let Some(e) = trouble {
        ui.add_space(4.0);
        ui.label(RichText::new(e).size(13.5).color(ACCENT_DANGER));
    }
}

/// Starting with Windows and reminding while the app is closed.
pub fn with_windows(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::background as back;
    let about = crate::i18n::say(
        "The small icon next to the clock reminds you of events and tasks when NoteTypeSys is closed, and opens it with a click. It starts with Windows and uses almost no memory.",
    );
    let (mut reminds, mut opens) = (back::reminds(), back::opens_with_windows());
    let was = (reminds, opens);
    group(ui, "With Windows", about, |ui| {
        row(
            ui,
            true,
            crate::i18n::say("Remind me when the app is closed"),
            |ui| {
                switch(ui, &mut reminds);
            },
        );
        row(
            ui,
            false,
            crate::i18n::say("Open when Windows starts"),
            |ui| {
                switch(ui, &mut opens);
            },
        );
    });
    let mut done = Ok(());
    if reminds != was.0 {
        done = back::set_reminds(reminds);
        back::leave_reminders(app);
    }
    if opens != was.1 {
        done = done.and(back::set_opens(opens));
    }
    if let Err(e) = done {
        app.notify(crate::i18n::fill("Windows did not allow it: {e}", &[&e]));
    }
}

pub fn show_folder(path: &Path) {
    let _ = std::process::Command::new(crate::guard::explorer())
        .arg(path)
        .spawn();
}

/// The sheet about a move. Call this every frame.
pub fn show(ctx: &Context, app: &mut NoteSysApp) {
    STATE.with_borrow_mut(|s| {
        if s.plan.is_some() {
            moving(ctx, app, s);
        }
    });
}

fn moving(ctx: &Context, app: &mut NoteSysApp, s: &mut State) {
    if let Some(end) = s.moving.as_ref().and_then(storage::Moving::poll) {
        s.moving = None;
        if end.is_ok() && s.plan.as_ref().is_some_and(|p| !p.0.there) {
            app.copies.set(s.copies);
        }
        match end.and_then(|()| crate::starting::again(ctx, false)) {
            Ok(()) => {
                s.plan = None;
                return;
            }
            Err(e) => s.trouble = Some(e),
        }
    }
    let Some((plan, knowledge)) = &mut s.plan else {
        return;
    };
    let busy = s.moving.is_some();
    let other = Some(app.knowledge_folder.path())
        .filter(|p| app.knowledge_folder.is_on() && *p != plan.picked);
    let done = match (busy, plan.there) {
        (true, _) => "",
        (_, true) => crate::i18n::say("Use it"),
        _ => crate::i18n::say("Move"),
    };
    let title = if plan.there {
        crate::i18n::say("Use this library")
    } else {
        crate::i18n::say("Move everything")
    };
    let out = sheet(ctx, "storage_sheet", title, done, 520.0, 520.0, |ui| {
        group(ui, "", "", |ui| {
            row(ui, true, crate::i18n::say("New folder"), |ui| {
                value(ui, &plan.to.display().to_string());
            });
            row(
                ui,
                false,
                crate::i18n::say("Knowledge as Markdown files"),
                |ui| {
                    ui.add_enabled_ui(!busy, |ui| switch(ui, knowledge));
                },
            );
            if !plan.there {
                let label = crate::i18n::say("A PDF or Word copy next to every notebook");
                row(ui, false, label, |ui| {
                    ui.add_enabled_ui(!busy, |ui| switch(ui, &mut s.copies));
                });
            }
        });
        ui.add_space(10.0);
        if s.copies && !plan.there {
            said(ui, crate::i18n::say(COPIES));
            ui.add_space(6.0);
        }
        if *knowledge {
            said(
                ui,
                &crate::i18n::fill(
                    "Your Knowledge pages become normal .md files in {}, and the pages that are there appear in Knowledge. Obsidian and NoteTypeSys can both work on them. Everything else goes into the folder NoteTypeSys inside it.",
                    &[&plan.picked.display()],
                ),
            );
            if let Some(p) = other {
                ui.add_space(6.0);
                let text = crate::i18n::fill(
                    "Knowledge leaves {}. The files there stay.",
                    &[&p.display()],
                );
                said(ui, &text);
            }
            ui.add_space(6.0);
        }
        said(
            ui,
            if plan.there {
                crate::i18n::say(
                    "There is already a NoteTypeSys library in this folder. It is opened as it is. The library you have now is not added to it and stays where it is.",
                )
            } else {
                crate::i18n::say(
                    "Everything is copied and every copy is checked. Then NoteTypeSys starts again and uses the new folder. The old folder stays until you remove it. If something goes wrong, nothing changes.",
                )
            },
        );
        ui.add_space(6.0);
        said(
            ui,
            crate::i18n::say(
                "In the folder of a cloud: make it available offline, and use NoteTypeSys on one computer at a time.",
            ),
        );
        if let Some(m) = &s.moving {
            ui.add_space(12.0);
            let bar = egui::ProgressBar::new(m.part()).fill(accent_color());
            ui.add(bar.desired_height(8.0));
            ui.add_space(6.0);
            said(ui, "Copying and checking\u{2026}");
        }
        if let Some(e) = &s.trouble {
            ui.add_space(8.0);
            ui.label(RichText::new(e).size(13.5).color(ACCENT_DANGER));
        }
    });
    if busy {
        if let (true, Some(m)) = (out.cancel, &s.moving) {
            m.cancel();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    } else if out.cancel {
        (s.plan, s.trouble) = (None, None);
    } else if out.done {
        s.trouble = None;
        app.save_all_dirty_and_push_cloud(false);
        let wake = ctx.clone();
        s.moving = Some(storage::start(
            plan.clone(),
            archive::app_data_dir(),
            *knowledge,
            move || wake.request_repaint(),
        ));
    }
}

/// The version of the app, and whether there is a newer one.
pub fn updates(ui: &mut Ui, app: &mut NoteSysApp) {
    let about = crate::i18n::say(
        "Asks GitHub once a day, or when you press the button. What it downloads is checked before it is used. A new version is installed when you close NoteTypeSys.",
    );
    group(ui, "Version", about, |ui| {
        STATE.with_borrow_mut(|s| update_rows(ui, app, &mut s.update));
        let on = &mut app.tools.update_by_itself;
        let changed = row(ui, false, "Automatic updates", |ui| {
            switch(ui, on).changed()
        });
        if changed && !*on {
            updater::forget();
        }
    });
}

fn update_rows(ui: &mut Ui, app: &mut NoteSysApp, update: &mut Update) {
    match update {
        Update::Looking(answer) => {
            if let Ok(a) = answer.try_recv() {
                *update = match a {
                    Ok(None) => Update::Newest,
                    Ok(Some(n)) => Update::There(n),
                    Err(e) => Update::Trouble(e),
                };
            }
        }
        Update::Fetching(newer, _, answer) => {
            if let Ok(a) = answer.try_recv() {
                let portable = updater::this_copy() == updater::Copy::Portable;
                let started = a.and_then(|setup| {
                    if portable {
                        updater::at_close(newer, setup, true);
                        return Ok(());
                    }
                    updater::forget();
                    std::process::Command::new(crate::guard::explorer())
                        .arg(&setup)
                        .spawn()
                        .map(drop)
                        .map_err(|e| e.to_string())
                });
                match started {
                    Ok(()) => {
                        // The installer cannot replace a program that runs.
                        app.notify(if portable {
                            "NoteTypeSys starts again with the new version"
                        } else {
                            "The installer opens. NoteTypeSys closes now"
                        });
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        *update = Update::There(newer.clone());
                    }
                    Err(e) => *update = Update::Trouble(e),
                }
            }
        }
        _ => {}
    }
    let mut next = None;
    row(ui, true, env!("CARGO_PKG_VERSION"), |ui| match update {
        Update::Looking(_) => {
            ui.add(egui::Spinner::new().size(16.0).color(accent_color()));
        }
        Update::Fetching(_, have, _) => {
            let part = have.load(Relaxed) as f32 / 1000.0;
            let bar = egui::ProgressBar::new(part).fill(accent_color());
            ui.add(bar.desired_height(8.0).desired_width(180.0));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        Update::There(n) if n.setup.is_some() => {
            if action_button(ui, None, crate::i18n::say("Install"), true).clicked()
                && let Some(setup) = n.setup.clone()
            {
                let (tell, told) = channel();
                let have = Arc::new(AtomicU64::new(0));
                let (count, ctx) = (have.clone(), ui.ctx().clone());
                JobPool::global().spawn_background(move || {
                    let _ = tell.send(updater::fetch(&setup, &count));
                    ctx.request_repaint();
                });
                next = Some(Update::Fetching(n.clone(), have, told));
            }
        }
        Update::There(_) => {
            if action_button(ui, None, crate::i18n::say("Open the download page"), true).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(updater::RELEASES));
            }
        }
        _ => {
            if action_button(ui, None, crate::i18n::say("Check for updates"), false).clicked() {
                let (tell, told) = channel();
                let ctx = ui.ctx().clone();
                JobPool::global().spawn_background(move || {
                    let _ = tell.send(updater::look());
                    ctx.request_repaint();
                });
                next = Some(Update::Looking(told));
            }
            if matches!(update, Update::Newest) {
                value(ui, crate::i18n::say("This is the newest version"));
            }
        }
    });
    match update {
        Update::There(n) | Update::Fetching(n, ..) => {
            ui.add_space(6.0);
            let head = crate::i18n::fill("Version {} is there", &[&n.version]);
            ui.label(RichText::new(head).size(FONT_ROW).color(text_primary()));
            let notes: String = n.notes.chars().take(1500).collect();
            if !notes.trim().is_empty() {
                ui.add_space(4.0);
                said(ui, notes.trim());
            }
        }
        Update::Trouble(e) => {
            ui.label(
                RichText::new(crate::i18n::heard(e))
                    .size(13.5)
                    .color(ACCENT_DANGER),
            );
        }
        _ => {}
    }
    if let Some(n) = next {
        *update = n;
    }
}

/// Starting without plugins and without a look of one's own.
pub fn safe_mode(ui: &mut Ui, app: &mut NoteSysApp) {
    let safe = crate::starting::is_safe();
    let about = crate::i18n::say(
        "If a plugin or a look causes trouble: starts without them. Your notes are not changed. It is offered by itself after two starts that broke off.",
    );
    group(ui, "Safe mode", about, |ui| {
        let label = if safe {
            crate::i18n::say("Safe mode is on")
        } else {
            crate::i18n::say("Start again in safe mode")
        };
        row(ui, true, label, |ui| {
            let button = if safe {
                crate::i18n::say("Leave")
            } else {
                crate::i18n::say("Restart")
            };
            if action_button(ui, None, button, false).clicked()
                && let Err(e) = crate::starting::again(ui.ctx(), !safe)
            {
                app.notify(e);
            }
        });
    });
}
