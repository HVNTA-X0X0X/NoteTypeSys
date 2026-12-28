//! The keyboard shortcuts sheet: press a shortcut, press the new keys, done.

use egui::{Id, RawInput, RichText, Sense, vec2};

use super::state::NoteSysApp;
use super::theme::*;
use super::{nsm, widgets};
use crate::model::keybindings::{KeyAction, KeyCombo, KeybindingMap, capture};

#[derive(Clone, Copy, Default)]
struct Sheet {
    open: bool,
    /// The action whose new keys are being pressed.
    choosing: Option<KeyAction>,
}

fn id() -> Id {
    Id::unique("shortcuts_sheet")
}

fn state(ctx: &egui::Context) -> Sheet {
    ctx.data(|d| d.get_temp(id())).unwrap_or_default()
}

pub fn open(ctx: &egui::Context) {
    let sheet = Sheet {
        open: true,
        choosing: None,
    };
    ctx.data_mut(|d| d.insert_temp(id(), sheet));
}

/// Takes the keys for the action being changed. True while it is, so nothing else reacts to them.
pub fn choose(ctx: &egui::Context, app: &mut NoteSysApp, raw: &mut RawInput) -> bool {
    let sheet = state(ctx);
    let Some(action) = sheet.choosing.filter(|_| sheet.open) else {
        return false;
    };
    if let Some(pressed) = capture(raw) {
        let done = Sheet {
            open: true,
            choosing: None,
        };
        ctx.data_mut(|d| d.insert_temp(id(), done));
        if let Some(combo) = pressed {
            assign(app, action, combo);
        }
    }
    true
}

fn assign(app: &mut NoteSysApp, action: KeyAction, combo: KeyCombo) {
    if let Some(other) = app.keys.assign(action, combo) {
        app.notify(crate::i18n::fill(
            "“{}” has no shortcut now",
            &[&crate::i18n::say(other.label())],
        ));
    }
    save(app);
}

fn save(app: &mut NoteSysApp) {
    if let Err(e) = app.keys.save() {
        app.notify(crate::i18n::fill(
            "Could not save the shortcuts: {e}",
            &[&e],
        ));
    }
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let mut sheet = state(ctx);
    if !sheet.open {
        return;
    }
    let mut reset = None;
    let mut reset_all = false;
    let out = widgets::settings_sheet(
        ctx,
        "shortcuts",
        "Keyboard shortcuts",
        "Done",
        520.0,
        680.0,
        |ui| {
            ui.label(
            RichText::new(
                crate::i18n::say("Select a shortcut and press the new keys. The buttons of a drawing tablet work \
                 too, if its own settings send keys."),
            )
            .size(12.5)
            .color(text_secondary()),
        );
            for (heading, actions) in KeyAction::GROUPS {
                widgets::group(ui, heading, "", |ui| {
                    for (i, &action) in actions.iter().enumerate() {
                        widgets::row(ui, i == 0, action.label(), |ui| {
                            let choosing = sheet.choosing == Some(action);
                            if keys(ui, &app.keys.bindings[&action], choosing, action.label()) {
                                sheet.choosing = (!choosing).then_some(action);
                            }
                            if app.keys.is_changed(action)
                                && nsm::icon_button(
                                    ui,
                                    ("undo", action),
                                    super::icons::IconKind::Undo,
                                    false,
                                    nsm::ButtonSize::Sm,
                                    crate::i18n::say("Back to the original"),
                                )
                                .clicked()
                            {
                                reset = Some(action);
                            }
                        });
                    }
                });
            }
            if KeyAction::all().any(|a| app.keys.is_changed(a)) {
                ui.add_space(14.0);
                reset_all = widgets::action_button(
                    ui,
                    None,
                    crate::i18n::say("Reset all shortcuts"),
                    false,
                )
                .clicked();
            }
        },
    );
    if let Some(action) = reset {
        assign(app, action, action.original());
    }
    if reset_all {
        app.keys = KeybindingMap::default();
        save(app);
    }
    if out.done || out.cancel {
        sheet = Sheet::default();
    }
    ctx.data_mut(|d| d.insert_temp(id(), sheet));
}

/// The key caps of one shortcut, as a button.
fn keys(ui: &mut egui::Ui, combo: &KeyCombo, choosing: bool, name: &str) -> bool {
    let caps = combo.caps();
    let text = match (choosing, caps.is_empty()) {
        (true, _) => crate::i18n::say("Press the new keys…").to_owned(),
        (false, true) => "None".to_owned(),
        (false, false) => caps.join("  "),
    };
    let font = egui::FontId::proportional(13.0);
    let color = if choosing {
        accent_ink()
    } else {
        text_secondary()
    };
    let galley = ui.painter().layout_no_wrap(text, font, color);
    let size = vec2(galley.size().x + 20.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| {
        let label = format!("{name}: {}", galley.text());
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label)
    });
    let fill = if choosing {
        accent_color().gamma_multiply(0.14)
    } else if resp.hovered() {
        toolbar_hover()
    } else {
        ui.visuals().extreme_bg_color
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    if focus_shown(&resp) {
        let ring = egui::Stroke::new(2.0_f32, accent_color());
        ui.painter()
            .rect_stroke(rect, 7.0, ring, egui::StrokeKind::Outside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
