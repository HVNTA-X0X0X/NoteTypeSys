//! "Last opened page": what was on the screen is noted, and shown again at the next start. What is
//! gone by then, or has a password, is not opened; the Home screen of Knowledge is shown instead.

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::state::{AppScreen, LibrarySection, NoteSysApp};
use crate::engine::knowledge_standalone::KnowledgeSection;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastView {
    /// A notebook or a text document.
    Notebook { id: Uuid, page: usize },
    /// The list of documents, or one of its folders.
    Documents { folder: Option<Uuid> },
    /// A screen of Knowledge; `item` is its page, database or tile board.
    Knowledge {
        section: KnowledgeSection,
        item: Option<Uuid>,
    },
    /// A day of the journal; `written` when there was something on it.
    Journal { day: NaiveDate, written: bool },
    Study {
        tab: super::school::Tab,
        set: Option<Uuid>,
    },
    /// Favourites, the Trash and the other lists.
    List(LibrarySection),
}

fn notebook(app: &NoteSysApp, id: Uuid) -> Option<&crate::model::library::NotebookMeta> {
    let found = app.library.notebooks.iter().find(|n| n.id == id)?;
    let here = !found.trashed && found.workspace == app.library.active_workspace;
    here.then_some(found)
}

fn now(ctx: &egui::Context, app: &NoteSysApp) -> Option<LastView> {
    if app.screen == AppScreen::Workspace {
        let doc = app.open_docs.get(app.active_tab)?;
        return Some(LastView::Notebook {
            id: doc.notebook.id,
            page: doc.active_page,
        });
    }
    let ks = &app.knowledge_space;
    Some(match app.library_ui.section {
        LibrarySection::Documents => LastView::Documents {
            folder: app.library_ui.current_folder_id,
        },
        LibrarySection::Knowledge if ks.active_section == KnowledgeSection::Journal => {
            let today = Local::now().date_naive();
            let day = super::knowledge_journal::shown_day(ctx).unwrap_or(today);
            let written = crate::engine::knowledge_journal::page_of(ks, day)
                .and_then(|id| ks.notes.iter().find(|n| n.id == id))
                .is_some_and(|n| n.blocks.iter().any(|b| !b.text.trim().is_empty()));
            LastView::Journal { day, written }
        }
        LibrarySection::Knowledge => LastView::Knowledge {
            section: ks.active_section,
            item: match ks.active_section {
                KnowledgeSection::Notes => ks.active_note_id,
                KnowledgeSection::Bases => ks.active_base_id,
                KnowledgeSection::Tiles => ks.active_tile_board_id,
                _ => None,
            },
        },
        LibrarySection::StudyDecks => LastView::Study {
            tab: app.school.tab,
            set: app.study.selected_deck_id,
        },
        other => LastView::List(other),
    })
}

/// Notes what is on the screen. Call this every frame.
pub fn record(ctx: &egui::Context, app: &mut NoteSysApp) {
    // While a notebook is on its way, the screen still shows where it was asked for.
    if app.import_ui.notebook_opener.is_busy() {
        return;
    }
    if let Some(view) = now(ctx, app)
        && app.resume.last_view.as_ref() != Some(&view)
    {
        app.resume.last_view = Some(view);
    }
}

fn home(app: &mut NoteSysApp) {
    app.screen = AppScreen::Library;
    app.library_ui.section = LibrarySection::Knowledge;
    app.knowledge_space.active_section = KnowledgeSection::Today;
    app.knowledge_space.trash_open = false;
}

/// Shows the last view again. Without one, the app opens as it always does.
pub fn restore(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(view) = app.resume.last_view.clone() else {
        return;
    };
    if !show(ctx, app, view) {
        home(app);
    }
}

/// False: it is not there any more, or must not be shown.
fn show(ctx: &egui::Context, app: &mut NoteSysApp, view: LastView) -> bool {
    match view {
        LastView::Notebook { id, page } => {
            let open = notebook(app, id).is_some_and(|n| !n.locked)
                && crate::model::archive::notebook_archive_path(id).exists();
            if open {
                app.resume.done = true;
                app.open_notebook_by_id(id, Some(page));
            }
            return open;
        }
        LastView::Documents { folder } => {
            let there = |id| {
                app.library.folders.iter().any(|f| {
                    f.id == id && !f.trashed && f.workspace == app.library.active_workspace
                })
            };
            if folder.is_some_and(|id| !there(id)) {
                return false;
            }
            app.library_ui.section = LibrarySection::Documents;
            app.library_ui.current_folder_id = folder;
        }
        LastView::Knowledge { section, item } => {
            let ks = &mut app.knowledge_space;
            if let Some(id) = item {
                match section {
                    KnowledgeSection::Notes => {
                        if !ks.notes.iter().any(|n| n.id == id && !n.trashed) {
                            return false;
                        }
                        ks.active_note_id = Some(id);
                    }
                    KnowledgeSection::Bases => {
                        if !ks.bases.iter().any(|b| b.id == id) {
                            return false;
                        }
                        ks.active_base_id = Some(id);
                    }
                    KnowledgeSection::Tiles => {
                        if !ks.tile_boards.iter().any(|b| b.id == id) {
                            return false;
                        }
                        ks.active_tile_board_id = Some(id);
                    }
                    _ => {}
                }
            }
            ks.active_section = section;
            ks.trash_open = false;
            app.library_ui.section = LibrarySection::Knowledge;
        }
        LastView::Journal { day, written } => {
            let ks = &mut app.knowledge_space;
            if written && crate::engine::knowledge_journal::page_of(ks, day).is_none() {
                return false;
            }
            ks.active_section = KnowledgeSection::Journal;
            ks.trash_open = false;
            app.library_ui.section = LibrarySection::Knowledge;
            super::knowledge_journal::go_to(ctx, day);
        }
        LastView::Study { tab, set } => {
            if set.is_some_and(|id| !app.library.flashcard_decks.iter().any(|d| d.id == id)) {
                return false;
            }
            super::school::show(app, tab);
            app.study.selected_deck_id = set;
        }
        LastView::List(section) => app.library_ui.section = section,
    }
    app.screen = AppScreen::Library;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (egui::Context, NoteSysApp) {
        let ctx = egui::Context::default();
        let app = NoteSysApp::with_context(&ctx, None);
        (ctx, app)
    }

    /// As the preferences keep it, then opened by a fresh app with the same data.
    fn again(ctx: &egui::Context, from: &NoteSysApp, to: &mut NoteSysApp) {
        let kept = serde_json::to_string(&from.resume).unwrap();
        to.resume = serde_json::from_str(&kept).unwrap();
        restore(ctx, to);
    }

    fn at_home(app: &NoteSysApp) -> bool {
        app.screen == AppScreen::Library
            && app.library_ui.section == LibrarySection::Knowledge
            && app.knowledge_space.active_section == KnowledgeSection::Today
    }

    #[test]
    fn knowledge_pages_journal_days_and_study_come_back() {
        let (ctx, mut a) = app();
        let (other, mut b) = app();
        let day = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
        let page = crate::engine::knowledge_journal::open_day(&mut a.knowledge_space, day);
        b.knowledge_space.notes = a.knowledge_space.notes.clone();

        a.library_ui.section = LibrarySection::Knowledge;
        a.knowledge_space.active_section = KnowledgeSection::Notes;
        a.knowledge_space.active_note_id = Some(page);
        record(&ctx, &mut a);
        again(&other, &a, &mut b);
        assert_eq!(b.knowledge_space.active_section, KnowledgeSection::Notes);
        assert_eq!(b.knowledge_space.active_note_id, Some(page));

        a.knowledge_space.active_section = KnowledgeSection::Journal;
        super::super::knowledge_journal::go_to(&ctx, day);
        record(&ctx, &mut a);
        again(&other, &a, &mut b);
        assert_eq!(b.knowledge_space.active_section, KnowledgeSection::Journal);
        assert_eq!(
            super::super::knowledge_journal::shown_day(&other),
            Some(day)
        );

        a.library_ui.section = LibrarySection::StudyDecks;
        a.school.tab = super::super::school::Tab::Exams;
        record(&ctx, &mut a);
        again(&other, &a, &mut b);
        assert_eq!(b.library_ui.section, LibrarySection::StudyDecks);
        assert!(b.school.tab == super::super::school::Tab::Exams);
    }

    #[test]
    fn what_is_gone_or_locked_leads_home() {
        let (ctx, mut a) = app();
        let gone = [
            LastView::Knowledge {
                section: KnowledgeSection::Notes,
                item: Some(Uuid::new_v4()),
            },
            LastView::Notebook {
                id: Uuid::new_v4(),
                page: 0,
            },
            LastView::Documents {
                folder: Some(Uuid::new_v4()),
            },
            LastView::Study {
                tab: super::super::school::Tab::Cards,
                set: Some(Uuid::new_v4()),
            },
            LastView::Journal {
                day: NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
                written: true,
            },
        ];
        for view in gone {
            a.library_ui.section = LibrarySection::Documents;
            a.resume.last_view = Some(view.clone());
            restore(&ctx, &mut a);
            assert!(at_home(&a), "{view:?}");
        }
        let nb = crate::model::document::Notebook::new_text_document("Secret", None);
        let mut meta = crate::model::archive::build_notebook_meta(&nb, 0);
        meta.workspace = a.library.active_workspace.clone();
        meta.locked = true;
        a.library.notebooks.push(meta);
        a.library_ui.section = LibrarySection::Documents;
        a.resume.last_view = Some(LastView::Notebook { id: nb.id, page: 0 });
        restore(&ctx, &mut a);
        assert!(at_home(&a));
        assert!(a.open_docs.is_empty() && a.overlays_ui.lock_prompt.is_none());
    }

    #[test]
    fn unlocked_notebook_and_existing_folder_restore_and_pref_round_trips() {
        struct RemoveOnDrop(std::path::PathBuf);
        impl Drop for RemoveOnDrop {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let (ctx, mut a) = app();
        let (other, mut b) = app();

        let mut prefs = crate::prefs::Prefs::default();
        prefs.start_with = crate::prefs::StartWith::Last;
        let prefs_json = serde_json::to_string(&prefs).unwrap();
        let prefs_back: crate::prefs::Prefs = serde_json::from_str(&prefs_json).unwrap();
        assert_eq!(prefs_back.start_with, crate::prefs::StartWith::Last);

        let mut folder = crate::model::library::Folder::new("Physics", None);
        folder.workspace = a.library.active_workspace.clone();
        let folder_id = folder.id;
        a.library.folders.push(folder.clone());
        b.library.folders.push(folder);
        a.library_ui.section = LibrarySection::Documents;
        a.library_ui.current_folder_id = Some(folder_id);
        record(&ctx, &mut a);
        again(&other, &a, &mut b);
        assert_eq!(b.library_ui.section, LibrarySection::Documents);
        assert_eq!(b.library_ui.current_folder_id, Some(folder_id));

        let mut nb = crate::model::document::Notebook::new(
            "Open Note",
            None,
            crate::model::document::CoverStyle::Navy,
            crate::model::document::PaperSize::A4,
            crate::model::document::PaperTemplate::RuledNarrow,
            crate::model::document::PaperTheme::White,
        );
        nb.pages.push(crate::model::document::Page::new(
            crate::model::document::PaperSize::A4,
            crate::model::document::PaperTemplate::RuledNarrow,
            crate::model::document::PaperTheme::White,
        ));
        let path = crate::model::archive::notebook_archive_path(nb.id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let _cleanup = RemoveOnDrop(path.clone());
        crate::model::archive::save_notes_archive(
            &path,
            &nb,
            &crate::model::archive::NotebookAssets::default(),
        )
        .unwrap();

        let mut meta = crate::model::archive::build_notebook_meta(&nb, 0);
        meta.workspace = b.library.active_workspace.clone();
        b.library.notebooks.push(meta);
        b.resume.last_view = Some(LastView::Notebook { id: nb.id, page: 1 });
        restore(&other, &mut b);
        assert!(b.resume.done);
        assert!(b.import_ui.notebook_opener.is_busy() || !b.open_docs.is_empty());
    }
}
