//! Settings > Gallery: templates, papers, plugins and styles to add with a click.

use std::sync::{Arc, Mutex};

use egui::{RichText, Ui};

use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::*;
use super::widgets::{action_button, group, row};
use crate::engine::gallery::{self, Item, Kind};
use crate::model::archive::{app_data_dir, write_file_atomically};
use crate::model::custom_templates::CustomPaperTemplate;

type Slot<T> = Arc<Mutex<Option<Result<T, String>>>>;

#[derive(Clone, Default)]
struct State {
    items: Vec<Item>,
    asking: Option<Slot<Vec<Item>>>,
    /// The item that is on its way.
    adding: Option<(Item, Slot<String>)>,
    looked: bool,
}

fn beside<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Slot<T> {
    let slot = Slot::<T>::default();
    let (out, ctx) = (slot.clone(), ctx.clone());
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let done = job();
        if let Ok(mut s) = out.lock() {
            *s = Some(done);
        }
        ctx.request_repaint();
    });
    slot
}

fn taken<T>(slot: &Slot<T>) -> Option<Result<T, String>> {
    slot.lock().ok()?.take()
}

pub fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    let id = egui::Id::unique("gallery");
    let mut me: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if me.items.is_empty() {
        me.items = gallery::own();
    }
    if let Some(done) = me.asking.as_ref().and_then(taken) {
        me.asking = None;
        match done {
            Ok(list) => (me.items, me.looked) = (list, true),
            Err(e) => app.notify(crate::i18n::fill(
                "The gallery could not be reached: {e}",
                &[&e],
            )),
        }
    }
    if let Some((item, slot)) = &me.adding
        && let Some(done) = taken(slot)
    {
        let done = done.and_then(|text| add(app, item, &text));
        app.notify(done.unwrap_or_else(|e| crate::i18n::fill("Could not add it: {e}", &[&e])));
        me.adding = None;
    }
    let kinds = [
        (
            Kind::Page,
            crate::i18n::say("Pages for Knowledge"),
            crate::i18n::say("They open as a new page that you can change."),
        ),
        (
            Kind::Paper,
            crate::i18n::say("Papers for notebooks"),
            crate::i18n::say("You find them with your own papers."),
        ),
        (
            Kind::Plugin,
            crate::i18n::say("Plugins"),
            crate::i18n::say("A new plugin stays off until you turn it on in Plugins."),
        ),
        (
            Kind::Style,
            crate::i18n::say("Styles for Knowledge"),
            crate::i18n::say("Your own style sheet is kept as style-before.css."),
        ),
    ];
    for (kind, title, about) in kinds {
        group(ui, title, about, |ui| {
            for (i, item) in me.items.iter().filter(|i| i.kind == kind).enumerate() {
                row(ui, i == 0, crate::i18n::say(&item.name), |ui| {
                    let busy = me.adding.is_some();
                    ui.add_enabled_ui(!busy, |ui| {
                        let label = if kind == Kind::Style {
                            crate::i18n::say("Use")
                        } else {
                            crate::i18n::say("Add")
                        };
                        if action_button(ui, None, label, false).clicked() {
                            let one = item.clone();
                            let slot = beside(ui.ctx(), move || gallery::content(&one));
                            me.adding = Some((item.clone(), slot));
                        }
                    });
                    let by = if item.author.is_empty() || item.author == "NoteTypeSys" {
                        String::new()
                    } else {
                        crate::i18n::fill(" By {}.", &[&item.author])
                    };
                    let about = RichText::new(format!("{}{by}", crate::i18n::say(&item.about)))
                        .color(text_muted());
                    ui.add(egui::Label::new(about).truncate());
                });
            }
        });
    }
    group(
        ui,
        "More",
        "New ones come from the project on GitHub, only when you ask. Each file is checked before it is added.",
        |ui| {
            row(ui, true, crate::i18n::say("Made by others"), |ui| {
                if action_button(ui, None, crate::i18n::say("Share yours"), false).clicked() {
                    let url = "https://github.com/HVNTA-X0X0X/NoteTypeSys/tree/main/gallery";
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                let label = match (&me.asking, me.looked) {
                    (Some(_), _) => crate::i18n::say("Looking\u{2026}"),
                    (_, true) => crate::i18n::say("Up to date"),
                    _ => crate::i18n::say("Look for new ones"),
                };
                if action_button(ui, None, label, false).clicked() && me.asking.is_none() {
                    me.asking = Some(beside(ui.ctx(), gallery::newest));
                }
            });
        },
    );
    ui.data_mut(|d| d.insert_temp(id, me));
}

/// Puts it where it belongs, and says so.
fn add(app: &mut NoteSysApp, item: &Item, text: &str) -> Result<String, String> {
    let name = &item.name;
    match item.kind {
        Kind::Page => {
            let ks = &mut app.knowledge_space;
            let id = crate::engine::knowledge_vault::add_markdown_page(ks, name, text, None);
            super::knowledge_panes::open_page(ks, id);
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            Ok(crate::i18n::fill(
                "{name} is a new page in Knowledge",
                &[&name],
            ))
        }
        Kind::Paper => {
            let paper: CustomPaperTemplate = serde_json::from_str(text)
                .map_err(|_| crate::i18n::say("this paper cannot be read").to_owned())?;
            let store = &mut app.custom_tpl.store;
            if !store.templates.iter().any(|t| t.name == paper.name) {
                store.create(paper);
                store.save()?;
            }
            Ok(crate::i18n::fill(
                "{name} is with your own papers",
                &[&name],
            ))
        }
        Kind::Plugin => {
            super::plugins::install(item, text)?;
            Ok(crate::i18n::fill(
                "{name} is in Plugins. Turn it on there.",
                &[&name],
            ))
        }
        Kind::Style => {
            let file = super::organize::style_file();
            let before = std::fs::read(&file).unwrap_or_default();
            if !before.is_empty() && before != text.as_bytes() {
                write_file_atomically(&app_data_dir().join("style-before.css"), &before)?;
            }
            write_file_atomically(&file, text.as_bytes())?;
            Ok(crate::i18n::fill(
                "Knowledge looks like {name} now",
                &[&name],
            ))
        }
    }
}
