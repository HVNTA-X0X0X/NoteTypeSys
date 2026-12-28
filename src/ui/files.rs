//! Keeps the files of the notebooks and the library in step, see [`crate::model::places`].

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use egui::Context;

use super::state::NoteSysApp;
use crate::model::places::{self, Look, News};
use crate::model::{lock, storage};

/// So long after the last change of the library its files get their names.
const QUIET: Duration = Duration::from_millis(1500);
/// So often at most the folder is looked through when the window is used again.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Files {
    changed: Option<Instant>,
    looking: Option<Receiver<Look>>,
    looked: Option<Instant>,
    was_away: bool,
}

impl Files {
    pub fn library_changed(&mut self) {
        self.changed = Some(Instant::now());
    }

    /// Names are about to change.
    pub fn is_unsettled(&self) -> bool {
        self.changed.is_some()
    }
}

fn cache() -> std::path::PathBuf {
    storage::cache_dir().join("places.json")
}

fn settle(app: &mut NoteSysApp) {
    let root = places::root();
    // The key of a notebook that is unlocked belongs to its path.
    let unlocked = |id| {
        let path = places::of(&root, id);
        path.is_some_and(|p| lock::key_for(&p).is_some())
    };
    if places::settle(&root, &mut app.library, unlocked) > 0 {
        app.persist_library();
    }
}

/// Before anything is open.
pub fn start(app: &mut NoteSysApp) {
    places::learn(&places::root(), &app.library);
    settle(app);
    #[cfg(not(test))]
    std::thread::spawn(|| {
        if let Err(e) = crate::engine::win_shell::register_previews() {
            log_info!("windows", "no previews in the Explorer: {e}");
        }
    });
}

/// When the app closes, after everything is saved.
pub fn finish(app: &mut NoteSysApp) {
    settle(app);
}

/// Something is writing notebooks that the library does not have yet.
fn is_busy(app: &NoteSysApp) -> bool {
    app.saver.any_busy()
        || app.import_ui.notebook_opener.is_busy()
        || app.import_ui.migration_rx.is_some()
}

pub fn tick(app: &mut NoteSysApp, ctx: &Context) {
    let busy = is_busy(app);
    if let Some(at) = app.files.changed {
        let left = QUIET.saturating_sub(at.elapsed());
        if left.is_zero() && !busy {
            app.files.changed = None;
            settle(app);
        } else {
            ctx.request_repaint_after(left.max(Duration::from_millis(200)));
        }
    }
    let here = ctx.input(|i| i.viewport().focused != Some(false));
    let back = std::mem::replace(&mut app.files.was_away, !here) && here;
    let long_ago = app.files.looked.is_none_or(|t| t.elapsed() > LOOK_AGAIN);
    let first = app.files.looked.is_none() && app.shown_window;
    if (back || first) && long_ago && app.files.looking.is_none() {
        app.files.looked = Some(Instant::now());
        let (tell, told) = std::sync::mpsc::channel();
        let (root, expected, wake) = (places::root(), places::expected(&app.library), ctx.clone());
        std::thread::spawn(move || {
            let _ = tell.send(places::look(&root, &cache(), &expected));
            wake.request_repaint();
        });
        app.files.looking = Some(told);
    }
    let Some(look) = app.files.looking.as_ref().and_then(|r| r.try_recv().ok()) else {
        return;
    };
    app.files.looking = None;
    // What is half done now is there the next time.
    if !busy {
        let news = places::follow(&places::root(), &mut app.library, look);
        take(app, news);
    }
}

/// Looks and follows at once, for a folder that was just filled.
pub fn follow_now(app: &mut NoteSysApp) {
    let root = places::root();
    places::learn(&root, &app.library);
    let look = places::look(&root, &cache(), &places::expected(&app.library));
    let news = places::follow(&root, &mut app.library, look);
    take(app, news);
    settle(app);
}

fn take(app: &mut NoteSysApp, news: News) {
    if news.is_empty() {
        return;
    }
    for (id, title) in news.renamed.iter().cloned() {
        match app.open_docs.iter_mut().find(|d| d.notebook.id == id) {
            Some(d) => {
                d.notebook.title = title;
                d.dirty = true;
            }
            None => {
                super::library_view::patch_notebook_archive_async(id, move |m| m.title = title);
            }
        }
    }
    match news.added.len() {
        0 => {}
        1 => app.notify("One notebook from your folder was added"),
        n => app.notify(crate::i18n::fill(
            "{} notebooks from your folder were added",
            &[&n],
        )),
    }
    app.persist_library();
}
