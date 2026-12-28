//! The macros sheet: a list to run from, and an editor for one macro.

use std::cell::RefCell;
use std::path::PathBuf;

use egui::{RichText, Ui};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::*;
use super::{nsm, widgets};
use crate::engine::macros::{Macro, MacroStep, TextAction, change_text};
use crate::engine::pdf_crop::{
    CropMarginsMm, CropScope, apply_crop_to_notebook, reset_crop_in_notebook,
};
use crate::model::archive::app_data_dir;

#[derive(Default)]
struct State {
    open: bool,
    macros: Option<Vec<Macro>>,
    editing: Option<Uuid>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn file() -> PathBuf {
    app_data_dir().join("macros.json")
}

impl State {
    fn macros(&mut self) -> &mut Vec<Macro> {
        self.macros.get_or_insert_with(|| {
            let saved = std::fs::read_to_string(file()).ok();
            let saved = saved.and_then(|s| Macro::read(&s));
            saved.unwrap_or_else(Macro::first_ones)
        })
    }

    fn save(&mut self) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self.macros()).map_err(|e| e.to_string())?;
        crate::model::archive::write_file_atomically(&file(), &json)
    }
}

pub fn open(_ctx: &egui::Context) {
    STATE.with_borrow_mut(|s| {
        s.open = true;
        s.editing = None;
    });
}

/// The macros by name, for the command palette.
pub fn list() -> Vec<(Uuid, String)> {
    let one = |m: &Macro| (m.id, m.name.clone());
    STATE.with_borrow_mut(|s| s.macros().iter().map(one).collect())
}

pub fn run(app: &mut NoteSysApp, id: Uuid) {
    let found = STATE.with_borrow_mut(|s| s.macros().iter().find(|m| m.id == id).cloned());
    let Some(found) = found else { return };
    let Some(doc) = app.active_doc_mut() else {
        app.notify("Open a notebook to run a macro");
        return;
    };
    // One step back undoes everything the macro did to the page.
    if found.steps.iter().any(|s| s.changes_page()) {
        doc.push_undo_snapshot(doc.active_page);
    }
    let mut nothing = Vec::new();
    for step in &found.steps {
        if !run_step(app, *step) {
            nothing.push(crate::i18n::say(step.label()));
        }
    }
    app.notify(if nothing.is_empty() {
        crate::i18n::fill("“{}” is done", &[&found.name])
    } else {
        crate::i18n::fill(
            "“{}”: nothing to do for “{}”",
            &[&found.name, &(nothing.join("”, “"))],
        )
    });
}

impl MacroStep {
    const fn changes_page(self) -> bool {
        !matches!(
            self,
            Self::CaptureRevisionSnapshot
                | Self::PromoteTapeToFlashcards
                | Self::ToggleFocusMode
                | Self::OpenExport
        )
    }
}

/// False if there was nothing for the step to do.
fn run_step(app: &mut NoteSysApp, step: MacroStep) -> bool {
    match step {
        MacroStep::ToggleFocusMode => {
            app.tools.canvas_focus_mode = !app.tools.canvas_focus_mode;
            return true;
        }
        MacroStep::OpenExport => {
            app.overlays_ui.export_sheet = Some(Default::default());
            return true;
        }
        MacroStep::PromoteTapeToFlashcards => {
            let Some(doc) = app.active_doc() else {
                return false;
            };
            let (id, title, p) = (doc.notebook.id, doc.notebook.title.clone(), doc.active_page);
            let cards = doc.notebook.pages.get(p).map(|page| {
                crate::engine::anki_fsrs::promote_page_tape_to_flashcards(id, &title, p, page)
            });
            let cards = cards.unwrap_or_default();
            let some = !cards.is_empty();
            if some {
                app.library.set_named(&title).cards.extend(cards);
                app.persist_library();
            }
            return some;
        }
        _ => {}
    }
    let Some(doc) = app.active_doc_mut() else {
        return false;
    };
    let p = doc.active_page;
    let chosen = if doc.lasso.page_index == p {
        doc.lasso.text_ids.clone()
    } else {
        Vec::new()
    };
    let done = match step {
        MacroStep::CropMargins10mm => {
            let margins = CropMarginsMm {
                left: 10.0,
                top: 10.0,
                right: 10.0,
                bottom: 10.0,
            };
            apply_crop_to_notebook(&mut doc.notebook, p, CropScope::CurrentPage, "", margins);
            true
        }
        MacroStep::ResetCrop => {
            reset_crop_in_notebook(&mut doc.notebook, p, CropScope::CurrentPage, "");
            true
        }
        MacroStep::CaptureRevisionSnapshot => {
            let (folder, note, assets) = (app_data_dir(), &doc.notebook, &doc.assets);
            crate::engine::snapshots::capture_snapshot(&folder, note, assets, "macro").is_ok()
        }
        _ => {
            let Some(page) = doc.notebook.pages.get_mut(p) else {
                return false;
            };
            match step {
                MacroStep::RevealAllTape | MacroStep::HideAllTape => {
                    let show = step == MacroStep::RevealAllTape;
                    page.tape_strips.iter_mut().for_each(|t| t.revealed = show);
                    !page.tape_strips.is_empty()
                }
                MacroStep::StraightenPageHandwriting => {
                    let ids: Vec<Uuid> = page.strokes.iter().map(|s| s.id).collect();
                    crate::engine::smart_ink::reflow_handwriting_selection(page, &ids, 165.0) > 0
                }
                MacroStep::BulletText => {
                    change_text(&mut page.text_boxes, &chosen, &[TextAction::bullets()])
                }
                _ => change_text(&mut page.text_boxes, &chosen, &[TextAction::checklist()]),
            }
        }
    };
    if done && step.changes_page() {
        doc.invalidate_quadtree(p);
        doc.notebook.touch();
        doc.dirty = true;
    }
    done
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !STATE.with_borrow(|s| s.open) {
        return;
    }
    let mut start = None;
    let mut problem = None;
    STATE.with_borrow_mut(|state| {
        let editing = state.editing;
        let mut now = editing;
        let macros = state.macros();
        let before = macros.clone();
        let title = if editing.is_some() {
            crate::i18n::say("Edit macro")
        } else {
            crate::i18n::say("Macros")
        };
        let done = if editing.is_some() {
            crate::i18n::say("Back")
        } else {
            crate::i18n::say("Done")
        };
        let out =
            widgets::settings_sheet(ctx, "macros", title, done, 480.0, 600.0, |ui| match editing
                .and_then(|id| macros.iter().position(|m| m.id == id))
            {
                Some(i) => {
                    if edit(ui, &mut macros[i]) {
                        macros.remove(i);
                        now = None;
                    }
                }
                None => overview(ui, macros, &mut now, &mut start),
            });
        let changed = *macros != before;
        if out.done && editing.is_some() {
            now = None;
        } else if out.done || out.cancel || start.is_some() {
            state.open = false;
        }
        state.editing = now;
        if changed {
            problem = state.save().err();
        }
    });
    if let Some(e) = problem {
        app.notify(crate::i18n::fill("Could not save the macros: {e}", &[&e]));
    }
    if let Some(id) = start {
        run(app, id);
    }
}

fn overview(
    ui: &mut Ui,
    macros: &mut Vec<Macro>,
    editing: &mut Option<Uuid>,
    start: &mut Option<Uuid>,
) {
    ui.label(
        RichText::new(crate::i18n::say(
            "A macro does several things to the open page at once.",
        ))
        .size(12.5)
        .color(text_secondary()),
    );
    for m in macros.iter() {
        let steps: Vec<_> = m
            .steps
            .iter()
            .map(|s| crate::i18n::say(s.label()))
            .collect();
        let steps = if steps.is_empty() {
            crate::i18n::say("No steps yet").to_owned()
        } else {
            steps.join(" · ")
        };
        widgets::group(ui, "", &steps, |ui| {
            widgets::row(ui, true, &m.name, |ui| {
                let h = 28.0;
                if nsm::button(
                    ui,
                    ("run", m.id),
                    None,
                    crate::i18n::say("Run"),
                    nsm::ButtonVariant::Primary,
                    h,
                )
                .clicked()
                {
                    *start = Some(m.id);
                }
                if nsm::button(
                    ui,
                    ("edit", m.id),
                    None,
                    crate::i18n::say("Edit"),
                    nsm::ButtonVariant::Ghost,
                    h,
                )
                .clicked()
                {
                    *editing = Some(m.id);
                }
            });
        });
    }
    ui.add_space(14.0);
    if widgets::action_button(
        ui,
        Some(IconKind::Plus),
        crate::i18n::say("New macro"),
        false,
    )
    .clicked()
    {
        let new = Macro::new(crate::i18n::say("New macro"), Vec::new());
        *editing = Some(new.id);
        macros.push(new);
    }
}

/// True if the macro is to be deleted.
fn edit(ui: &mut Ui, m: &mut Macro) -> bool {
    widgets::group(ui, "", "", |ui| {
        widgets::row(ui, true, crate::i18n::say("Name"), |ui| {
            ui.add(line_edit(&mut m.name).desired_width(260.0));
        });
    });
    let (mut remove, mut up) = (None, None);
    if !m.steps.is_empty() {
        widgets::group(ui, "Steps, from top to bottom", "", |ui| {
            for (i, step) in m.steps.iter().enumerate() {
                widgets::row(ui, i == 0, crate::i18n::say(step.label()), |ui| {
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
                        remove = Some(i);
                    }
                    if i > 0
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
                });
            }
        });
    }
    if let Some(i) = up {
        m.steps.swap(i, i - 1);
    }
    if let Some(i) = remove {
        m.steps.remove(i);
    }
    widgets::group(ui, "Add a step", "", |ui| {
        for (i, step) in MacroStep::ALL.into_iter().enumerate() {
            widgets::row(ui, i == 0, crate::i18n::say(step.label()), |ui| {
                let size = nsm::ButtonSize::Sm;
                if nsm::icon_button(
                    ui,
                    ("add", i),
                    IconKind::Plus,
                    false,
                    size,
                    crate::i18n::say("Add"),
                )
                .clicked()
                {
                    m.steps.push(step);
                }
            });
        }
    });
    ui.add_space(14.0);
    widgets::action_button(
        ui,
        Some(IconKind::Trash),
        crate::i18n::say("Delete macro"),
        false,
    )
    .clicked()
}
