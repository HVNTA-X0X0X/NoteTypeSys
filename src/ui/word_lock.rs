//! Asking for the password of a Word file, to open one and to save one.

use std::path::PathBuf;

use egui::RichText;

use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{group, row, sheet};
use crate::i18n::{fill, say};

pub enum Ask {
    Open(PathBuf, String, Option<String>),
    /// The file that is to be locked, its title, and the password twice.
    Save(Vec<u8>, String, String, String),
}

fn secret(ui: &mut egui::Ui, first: bool, label: &str, text: &mut String) {
    row(ui, first, label, |ui| {
        ui.add(line_edit(text).password(true).desired_width(200.0));
    });
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut ask) = app.overlays_ui.word_lock.take() else {
        return;
    };
    match &mut ask {
        Ask::Open(path, password, wrong) => {
            let out = sheet(
                ctx,
                "word_open",
                "This file has a password",
                "Open",
                420.0,
                260.0,
                |ui| {
                    group(ui, "", "", |ui| secret(ui, true, say("Password"), password));
                    if let Some(w) = wrong {
                        ui.label(RichText::new(say(w)).size(13.0).color(status_danger()));
                    }
                },
            );
            if out.done {
                let folder = app.library_ui.current_folder_id;
                match crate::engine::office::import_locked(path, password, folder) {
                    Ok((mut nb, assets)) => {
                        nb.workspace = app.library.active_workspace.clone();
                        app.create_and_open_notebook(nb, assets);
                        return;
                    }
                    Err(e) => *wrong = Some(e),
                }
            }
            if out.cancel {
                return;
            }
        }
        Ask::Save(bytes, title, password, again) => {
            let out = sheet(
                ctx,
                "word_save",
                "Save with a password",
                "Save",
                420.0,
                300.0,
                |ui| {
                    let about = say("Without the password nobody can open the file, you neither.");
                    group(ui, "", about, |ui| {
                        secret(ui, true, say("Password"), password);
                        secret(ui, false, say("Once more"), again);
                    });
                },
            );
            if out.cancel {
                return;
            }
            if out.done && !password.is_empty() && password == again {
                let picked = rfd::FileDialog::new()
                    .set_file_name(format!("{title}.docx"))
                    .add_filter("docx", &["docx"])
                    .save_file();
                if let Some(path) = picked {
                    let done = crate::engine::docx_lock::lock(bytes, password)
                        .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()));
                    match done {
                        Ok(()) => app.notify(fill("Saved {}", &[&path.display()])),
                        Err(e) => app.notify(fill("Export failed: {e}", &[&e])),
                    }
                }
                return;
            }
        }
    }
    app.overlays_ui.word_lock = Some(ask);
}
