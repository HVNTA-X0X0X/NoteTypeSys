//! Lua plugins in the app: running their commands on the open notebook, their dialogs, and
//! Settings > Plugins.

use crate::ui::spoken::Tip as _;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers, RichText, Ui};

use super::icons::IconKind;
use super::state::{ActiveTool, AppScreen, NoteSysApp};
use super::theme::*;
use super::widgets::{action_button, group, row, switch};
use crate::engine::lua_plugins::{self, About, Argument, Event, Host, Plugin};
use crate::engine::macros::{self, TextPlugin};

struct Entry {
    about: About,
    on: bool,
    /// Started when it is switched on; the reason if that failed.
    plugin: Option<Result<Plugin, String>>,
    shortcuts: Vec<(KeyboardShortcut, usize)>,
}

struct Question {
    plugin: usize,
    message: String,
    buttons: Vec<(i64, String)>,
    callback: String,
    error: bool,
}

/// A JSON file that changes text.
struct TextEntry {
    /// The file name, which is what the list of plugins in use holds.
    file: String,
    on: bool,
    plugin: Result<TextPlugin, String>,
}

/// Commands of text plugins count from here, those of Lua plugins from 0.
const TEXT: u16 = 1 << 15;

#[derive(Default)]
struct State {
    found: bool,
    entries: Vec<Entry>,
    texts: Vec<TextEntry>,
    questions: VecDeque<Question>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn folder() -> PathBuf {
    crate::model::archive::app_data_dir().join("plugins")
}

fn start(entry: &mut Entry) {
    entry.shortcuts.clear();
    entry.plugin = entry.on.then(|| Plugin::load(entry.about.clone()));
    if let Some(Ok(plugin)) = &entry.plugin {
        entry.shortcuts = (plugin.commands.iter().enumerate())
            .filter_map(|(i, c)| Some((shortcut(c.accelerator.as_deref()?)?, i)))
            .collect();
    }
}

impl State {
    /// Look through the plugin folder again. New plugins stay off until the user turns them on.
    fn reload(&mut self) {
        self.found = true;
        self.questions.clear();
        let on: BTreeSet<String> = std::fs::read(folder().join("enabled.json"))
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .filter(|_| !crate::starting::is_safe())
            .unwrap_or_default();
        self.entries = lua_plugins::find(&folder())
            .into_iter()
            .map(|about| {
                let mut entry = Entry {
                    on: on.contains(&about.name),
                    about,
                    plugin: None,
                    shortcuts: Vec::new(),
                };
                start(&mut entry);
                entry
            })
            .collect();
        let texts = macros::text_plugins(&folder()).into_iter();
        self.texts = texts
            .map(|(path, plugin)| {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                TextEntry {
                    on: on.contains(&*file),
                    file: file.into_owned(),
                    plugin,
                }
            })
            .collect();
    }

    fn remember(&self) -> Result<(), String> {
        if crate::starting::is_safe() {
            return Err(crate::i18n::say("Plugins stay off in safe mode").into());
        }
        let on: Vec<&str> = (self.entries.iter())
            .filter(|e| e.on)
            .map(|e| e.about.name.as_str())
            .chain(self.texts.iter().filter(|t| t.on).map(|t| t.file.as_str()))
            .collect();
        let json = serde_json::to_vec(&on).map_err(|e| e.to_string())?;
        crate::model::archive::write_file_atomically(&folder().join("enabled.json"), &json)
            .map_err(|e| e.to_string())
    }
}

/// `<Control><Shift>l` as a shortcut.
fn shortcut(text: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::NONE;
    let mut rest = text.trim();
    while let Some(inner) = rest.strip_prefix('<') {
        let (name, after) = inner.split_once('>')?;
        modifiers |= match name.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "primary" => Modifiers::COMMAND,
            "shift" => Modifiers::SHIFT,
            "alt" => Modifiers::ALT,
            _ => return None,
        };
        rest = after;
    }
    let key = Key::from_name(rest).or_else(|| Key::from_name(&rest.to_ascii_uppercase()))?;
    let function = (Key::F1..=Key::F35).contains(&key);
    // A bare letter would fire while writing.
    (function || modifiers.command || modifiers.alt).then(|| KeyboardShortcut::new(modifiers, key))
}

/// The commands on offer: plugin, command and label.
pub fn commands() -> Vec<(u16, u16, String)> {
    STATE.with_borrow(|state| {
        let mut list = Vec::new();
        for (p, entry) in state.entries.iter().enumerate() {
            if let Some(Ok(plugin)) = &entry.plugin {
                for (c, command) in plugin.commands.iter().enumerate() {
                    if !command.label.is_empty() {
                        list.push((p as u16, c as u16, command.label.clone()));
                    }
                }
            }
        }
        for (i, text) in state.texts.iter().enumerate() {
            if let (true, Ok(plugin)) = (text.on, &text.plugin) {
                list.push((TEXT + i as u16, 0, plugin.name.clone()));
            }
        }
        list
    })
}

fn change_text(app: &mut NoteSysApp, index: usize) {
    let actions = STATE.with_borrow(|s| {
        let plugin = s.texts.get(index)?.plugin.as_ref().ok()?;
        Some(plugin.actions.clone())
    });
    let (Some(actions), Some(doc)) = (actions, app.active_doc_mut()) else {
        return;
    };
    let p = doc.active_page;
    let mut chosen = Vec::new();
    if doc.lasso.page_index == p {
        chosen.clone_from(&doc.lasso.text_ids);
    }
    let Some(page) = doc.notebook.pages.get(p) else {
        return;
    };
    let mut boxes = page.text_boxes.clone();
    if macros::change_text(&mut boxes, &chosen, &actions) {
        doc.push_undo_snapshot(p);
        doc.notebook.pages[p].text_boxes = boxes;
        doc.invalidate_quadtree(p);
    } else {
        app.notify("There was no text to change on this page");
    }
}

/// Run a command from the palette.
pub fn run_command(app: &mut NoteSysApp, plugin: u16, command: u16) {
    if plugin >= TEXT {
        change_text(app, usize::from(plugin - TEXT));
        return;
    }
    let found = STATE.with_borrow(
        |state| match &state.entries.get(usize::from(plugin))?.plugin {
            Some(Ok(p)) => {
                let c = p.commands.get(usize::from(command))?;
                Some((c.callback.clone(), c.mode))
            }
            _ => None,
        },
    );
    if let Some((callback, mode)) = found {
        let argument = mode.map_or(Argument::None, Argument::Number);
        call(app, usize::from(plugin), &callback, argument);
    }
}

fn call(app: &mut NoteSysApp, plugin: usize, callback: &str, argument: Argument) {
    if callback.is_empty() {
        return;
    }
    let tools = &app.tools;
    let mut host = Host {
        pen: (tools.active_pen_color(), tools.active_pen_width()),
        highlighter: (tools.active_hl_color(), tools.active_hl_width()),
        highlighting: tools.active_tool == ActiveTool::Highlighter,
        palette: tools.pen_colors.to_vec(),
        ..Host::default()
    };
    let doc = match app.active_doc_mut() {
        Some(doc) if doc.unhydrated_pages.is_empty() => doc,
        Some(_) => {
            app.notify("The notebook is still opening. Try again in a moment");
            return;
        }
        None => {
            app.notify("Open a notebook to use plugins");
            return;
        }
    };
    host.notebook = doc.notebook.clone();
    host.assets = doc.assets.clone();
    host.page = doc.active_page;
    host.zoom = doc.zoom;
    if doc.lasso.page_index == doc.active_page {
        let lasso = &doc.lasso;
        host.selection = [
            &lasso.stroke_ids,
            &lasso.shape_ids,
            &lasso.text_ids,
            &lasso.image_ids,
        ]
        .into_iter()
        .flatten()
        .copied()
        .collect();
    }
    let result = STATE.with_borrow(|state| {
        match state.entries.get(plugin).and_then(|e| e.plugin.as_ref()) {
            Some(Ok(p)) => p.call(callback, argument, host),
            _ => Err(crate::i18n::say("The plugin is no longer there").into()),
        }
    });
    match result {
        Ok(after) => take_over(app, plugin, after),
        Err(e) => {
            log_warn!("plugin", "{e}");
            app.notify(crate::i18n::fill("Plugin: {e}", &[&e]));
        }
    }
}

/// Adopt the document a command left behind, then do what it asked for.
fn take_over(app: &mut NoteSysApp, plugin: usize, after: Host) {
    if let Some(doc) = app.active_doc_mut() {
        if after.changed {
            for index in 0..doc.notebook.pages.len() {
                if after.touched.contains(&doc.notebook.pages[index].id) {
                    doc.push_undo_snapshot(index);
                }
            }
            doc.notebook = after.notebook;
            doc.assets = after.assets;
            doc.quadtrees.clear();
            doc.quadtrees.resize(doc.notebook.pages.len(), None);
            doc.notebook.touch();
            doc.dirty = true;
        }
        if after.page != doc.active_page || after.page >= doc.notebook.pages.len() {
            doc.go_to_page(after.page);
        }
        doc.lasso.clear();
        if !after.selection.is_empty()
            && let Some(page) = doc.notebook.pages.get(doc.active_page)
        {
            let chosen = |id: &uuid::Uuid| after.selection.contains(id);
            doc.lasso.page_index = doc.active_page;
            let (lasso, all) = (&mut doc.lasso, page);
            lasso.stroke_ids = all.strokes.iter().map(|s| s.id).filter(chosen).collect();
            lasso.shape_ids = all.shapes.iter().map(|s| s.id).filter(chosen).collect();
            lasso.text_ids = all.text_boxes.iter().map(|s| s.id).filter(chosen).collect();
            lasso.image_ids = all.images.iter().map(|s| s.id).filter(chosen).collect();
            lasso.recompute_bounds(page);
        }
    }
    for event in after.events {
        match event {
            Event::Dialog {
                message,
                buttons,
                callback,
                error,
            } => STATE.with_borrow_mut(|state| {
                state.questions.push_back(Question {
                    plugin,
                    message,
                    buttons,
                    callback,
                    error,
                });
            }),
            Event::SaveDialog { callback, name } => {
                let path = save_as(&name);
                let path = path.map_or(String::new(), |p| p.to_string_lossy().into_owned());
                call(app, plugin, &callback, Argument::Path(path));
            }
            Event::OpenDialog { callback, kinds } => {
                let endings: Vec<&str> = (kinds.iter())
                    .map(|k| k.trim_start_matches(['*', '.']))
                    .filter(|k| !k.is_empty())
                    .collect();
                let mut dialog = rfd::FileDialog::new();
                if !endings.is_empty() {
                    dialog = dialog.add_filter(crate::i18n::say("Files"), &endings);
                }
                let path = dialog.pick_file();
                let path = path.map_or(String::new(), |p| p.to_string_lossy().into_owned());
                call(app, plugin, &callback, Argument::Opened(path));
            }
            Event::Export { mut job, notebook } => {
                let Some(path) = save_as(&job.output.to_string_lossy()) else {
                    continue;
                };
                job.output = path;
                let Some(doc) = app.active_doc_mut() else {
                    continue;
                };
                let message = match crate::cli::write(&job, *notebook, &doc.assets) {
                    Ok(files) if files.len() == 1 => crate::i18n::say("Exported").to_owned(),
                    Ok(files) => crate::i18n::fill(
                        "Exported {}",
                        &[&(crate::ui::count_of(files.len(), "file"))],
                    ),
                    Err(e) => crate::i18n::fill("Could not export: {e}", &[&e]),
                };
                app.notify(message);
            }
            Event::ToolColor { highlighter, color } => {
                let tools = &mut app.tools;
                let (colors, index) = match highlighter {
                    Some(true) => (&mut tools.hl_colors, tools.hl_color_idx),
                    Some(false) => (&mut tools.pen_colors, tools.pen_color_idx),
                    None => continue,
                };
                let slot = index.min(colors.len() - 1);
                colors[slot] = crate::model::ink::RgbaColor {
                    a: colors[slot].a,
                    ..color
                };
            }
            Event::SnapToGrid(on) => app.snap.snap_to_grid = on,
            Event::Zoom(zoom) => {
                if let Some(doc) = app.active_doc_mut() {
                    doc.zoom = zoom;
                }
            }
            Event::ScrollTo(page) => {
                if let Some(doc) = app.active_doc_mut() {
                    doc.go_to_page(page);
                }
            }
            Event::Undo => super::toolbar_view::perform_undo(app),
            Event::Redo => super::toolbar_view::perform_redo(app),
        }
    }
}

fn save_as(name: &str) -> Option<PathBuf> {
    let name = std::path::Path::new(name).file_name()?.to_string_lossy();
    rfd::FileDialog::new().set_file_name(name).save_file()
}

/// Shortcuts and dialogs, once a frame.
pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    STATE.with_borrow_mut(|state| {
        if !state.found {
            state.reload();
        }
    });
    if app.screen == AppScreen::Workspace && !ctx.egui_wants_keyboard_input() {
        let pressed = STATE.with_borrow(|state| {
            (state.entries.iter().enumerate()).find_map(|(p, entry)| {
                let hit = |s: &KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(s));
                let (_, c) = entry.shortcuts.iter().find(|(s, _)| hit(s))?;
                Some((p as u16, *c as u16))
            })
        });
        if let Some((plugin, command)) = pressed {
            run_command(app, plugin, command);
        }
    }

    let Some(question) = STATE.with_borrow_mut(|state| state.questions.pop_front()) else {
        return;
    };
    let mut answer = None;
    let (_, closed) = super::surfaces::nsm_modal_shell(ctx, "plugin_question", 360.0, |ui| {
        if question.error {
            ui.label(RichText::new(crate::i18n::say("Something went wrong")).strong());
            ui.add_space(4.0);
        }
        ui.label(&question.message);
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            for (i, (value, label)) in question.buttons.iter().enumerate() {
                if action_button(ui, None, label, i == 0).clicked() {
                    answer = Some(*value);
                }
            }
        });
    });
    match answer {
        Some(value) => call(
            app,
            question.plugin,
            &question.callback,
            Argument::Number(value),
        ),
        None if !closed => STATE.with_borrow_mut(|state| state.questions.push_front(question)),
        None => {}
    }
}

/// A plugin from the gallery. Own changes to one of the same name are not lost.
pub fn install(item: &crate::engine::gallery::Item, text: &str) -> Result<(), String> {
    let write = |file: &std::path::Path, text: &str| {
        let same = std::fs::read_to_string(file).is_ok_and(|t| t == text);
        if file.exists() && !same {
            return Err(crate::i18n::say("there is another plugin with this name").to_owned());
        }
        std::fs::write(file, text).map_err(|e| e.to_string())
    };
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    if item.file.ends_with(".json") {
        write(&folder().join(&item.file), text)?;
    } else {
        let own = folder().join(&item.name);
        std::fs::create_dir_all(&own).map_err(|e| e.to_string())?;
        let (ini, main) = crate::engine::gallery::plugin_files(item, text);
        write(&own.join("main.lua"), &main)?;
        write(&own.join("plugin.ini"), &ini)?;
    }
    STATE.with_borrow_mut(State::reload);
    Ok(())
}

fn add_example() -> Result<(), String> {
    let folder = folder();
    let example = folder.join("Example");
    std::fs::create_dir_all(&example).map_err(|e| e.to_string())?;
    let (name, text) = macros::EXAMPLE;
    let files = lua_plugins::EXAMPLE
        .iter()
        .map(|(n, t)| (example.join(n), *t));
    for (file, text) in files.chain([(folder.join(name), text)]) {
        // Never over someone's own changes.
        if !file.exists() {
            std::fs::write(file, text).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Settings > Plugins.
pub fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    let mut problem = None;
    STATE.with_borrow_mut(|state| {
        if !state.found {
            state.reload();
        }
        if state.entries.is_empty() && state.texts.is_empty() {
            let text = crate::i18n::say("Add the example below, or put the folder of a plugin into the plugins folder.");
            super::empty::show(ui, IconKind::Elements, crate::i18n::say("No plugins yet"), text, None);
        }
        let mut toggled = false;
        for entry in &mut state.entries {
            let about = &entry.about;
            let details = [&about.version, &about.author]
                .into_iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ");
            let mut switched = false;
            group(ui, "", &about.description, |ui| {
                switched = row(ui, true, &about.name, |ui| {
                    switch(ui, &mut entry.on).changed()
                });
                if !details.is_empty() {
                    row(ui, false, crate::i18n::say("Version and author"), |ui| {
                        ui.label(RichText::new(&details).color(text_muted()));
                    });
                }
                match &entry.plugin {
                    Some(Ok(plugin)) => {
                        for command in &plugin.commands {
                            row(ui, false, &command.label, |ui| {
                                let keys = command.accelerator.as_deref().and_then(shortcut);
                                if let Some(keys) = keys {
                                    ui.label(
                                        RichText::new(ui.ctx().format_shortcut(&keys))
                                            .color(text_muted()),
                                    );
                                }
                            });
                        }
                    }
                    Some(Err(e)) => {
                        row(ui, false, crate::i18n::say("Could not start"), |ui| {
                            ui.add(egui::Label::new(RichText::new(e).color(text_muted())).truncate())
                                .tip(e);
                        });
                    }
                    None => {}
                }
            });
            if switched {
                start(entry);
                toggled = true;
            }
        }
        for text in &mut state.texts {
            match &text.plugin {
                Ok(plugin) => group(ui, "", &plugin.description, |ui| {
                    toggled |= row(ui, true, &plugin.name, |ui| {
                        switch(ui, &mut text.on).changed()
                    });
                }),
                Err(e) => group(ui, "", e, |ui| {
                    row(ui, true, &text.file, |ui| {
                        ui.label(RichText::new(crate::i18n::say("Not readable")).color(text_muted()));
                    });
                }),
            }
        }
        if toggled {
            problem = state.remember().err();
        }
        group(
            ui,
            "Manage",
            "Plugins are written in Lua, and many made for Xournal++ work too. Simple ones that only change text are a JSON file. They can change the open notebook, but not reach your files or the internet. Find their commands with Ctrl+K.",
            |ui| {
                row(ui, true, crate::i18n::say("Folder with your plugins"), |ui| {
                    if action_button(ui, None, crate::i18n::say("Reload"), false).clicked() {
                        state.reload();
                    }
                    if action_button(ui, None, crate::i18n::say("Show"), false).clicked() {
                        super::settings::open_folder(&folder());
                    }
                });
                row(ui, false, crate::i18n::say("Examples"), |ui| {
                    if action_button(ui, None, crate::i18n::say("Add"), false).clicked() {
                        problem = add_example().err();
                        state.reload();
                    }
                });
            },
        );
    });
    if let Some(e) = problem {
        app.notify(crate::i18n::fill("Could not save: {e}", &[&e]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators_are_understood() {
        let keys = shortcut("<Control><Shift>l").unwrap();
        assert!(keys.modifiers.command && keys.modifiers.shift && !keys.modifiers.alt);
        assert_eq!(keys.logical_key, Key::L);
        assert_eq!(shortcut("F7").unwrap().logical_key, Key::F7);
        assert!(shortcut("a").is_none() && shortcut("<Shift>a").is_none());
        assert!(shortcut("<Hyper>a").is_none() && shortcut("").is_none());
    }
}
