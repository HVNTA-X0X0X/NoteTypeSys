//! Accessible Translate sheet matching NoteTypeSys's Settings modal format.

use egui::{Color32, RichText, Vec2};
use uuid::Uuid;

use crate::engine::translate::Lang;
use crate::model::ink::{RgbaColor, TextBox};

use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, dropdown, group, section_label, settings_sheet};

pub fn show_translate_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.translate_ui.open {
        return;
    }

    let sel_text = app.text_select.selected_text.trim().to_string();
    let active_page_text = app.active_doc().and_then(|d| {
        d.notebook
            .pages
            .get(d.active_page)
            .map(|p| p.searchable_text().trim().to_string())
    });

    let mut run_translate = false;
    let out = settings_sheet(
        ctx,
        "translate_sheet",
        "Translate",
        "Done",
        580.0,
        620.0,
        |ui| {
            section_label(ui, "Languages");
            group(ui, "", "", |ui| {
                super::widgets::row_icon(ui, true, Some(IconKind::Translate), "From", |ui| {
                    let items: Vec<(Lang, &'static str)> = Lang::ALL_SOURCE
                        .iter()
                        .map(|&l| (l, crate::i18n::say(l.label())))
                        .collect();
                    dropdown(
                        ui,
                        "tr_from_lang",
                        crate::i18n::say(app.translate_ui.from.label()),
                        &mut app.translate_ui.from,
                        &items,
                    );
                });
                super::widgets::row_icon(ui, false, Some(IconKind::Translate), "To", |ui| {
                    let items: Vec<(Lang, &'static str)> = Lang::ALL_TARGET
                        .iter()
                        .map(|&l| (l, crate::i18n::say(l.label())))
                        .collect();
                    dropdown(
                        ui,
                        "tr_to_lang",
                        crate::i18n::say(app.translate_ui.to.label()),
                        &mut app.translate_ui.to,
                        &items,
                    );
                });
                super::widgets::row_icon(ui, false, Some(IconKind::Swap), "Direction", |ui| {
                    if action_button(
                        ui,
                        Some(IconKind::Swap),
                        crate::i18n::say("Swap Languages"),
                        false,
                    )
                    .clicked()
                        && app.translate_ui.from != Lang::Auto
                    {
                        std::mem::swap(&mut app.translate_ui.from, &mut app.translate_ui.to);
                    }
                });
            });

            section_label(ui, "Source text");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if !sel_text.is_empty()
                    && action_button(
                        ui,
                        Some(IconKind::TextBox),
                        crate::i18n::say("Use Selection"),
                        false,
                    )
                    .clicked()
                {
                    app.translate_ui.source = sel_text.clone();
                    run_translate = true;
                }
                if let Some(ref pg_txt) = active_page_text
                    && !pg_txt.is_empty()
                    && action_button(
                        ui,
                        Some(IconKind::Page),
                        crate::i18n::say("Use Page Text"),
                        false,
                    )
                    .clicked()
                {
                    app.translate_ui.source = pg_txt.clone();
                    run_translate = true;
                }
                if app.active_doc().is_some()
                    && action_button(
                        ui,
                        Some(IconKind::Highlighter),
                        crate::i18n::say("Mark on PDF / Page"),
                        true,
                    )
                    .clicked()
                {
                    app.translate_ui.pick_mode = true;
                    app.translate_ui.open = false;
                    app.text_select.drag = None;
                }
                if action_button(ui, Some(IconKind::Paste), crate::i18n::say("Paste"), false)
                    .clicked()
                    && let Ok(mut cb) = arboard::Clipboard::new()
                    && let Ok(txt) = cb.get_text()
                {
                    app.translate_ui.source = txt;
                }
                if !app.translate_ui.source.is_empty()
                    && action_button(ui, Some(IconKind::Close), crate::i18n::say("Clear"), false)
                        .clicked()
                {
                    app.translate_ui.source.clear();
                    app.translate_ui.output.clear();
                    app.translate_ui.error = None;
                    app.translate_ui.detected_from = None;
                }
            });
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut app.translate_ui.source)
                    .hint_text(crate::i18n::say(
                        "Enter, paste, or select note/PDF text to translate\u{2026}",
                    ))
                    .desired_rows(4)
                    .desired_width(ui.available_width()),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let busy = app.translate_ui.service.is_busy();
                let lbl = if busy {
                    crate::i18n::say("Translating\u{2026}")
                } else {
                    "Translate"
                };
                if ui
                    .add_enabled_ui(!busy && !app.translate_ui.source.trim().is_empty(), |ui| {
                        action_button(ui, Some(IconKind::Translate), lbl, true)
                    })
                    .inner
                    .clicked()
                {
                    run_translate = true;
                }
                if busy {
                    ui.add_space(8.0);
                    ui.spinner();
                }
            });

            ui.add_space(4.0);
            ui.label(
                RichText::new(crate::i18n::say(
                    "The text is sent to the online service MyMemory to translate it.",
                ))
                .size(FONT_SUBTITLE)
                .color(text_secondary()),
            );

            if app.translate_ui.from != Lang::Auto && app.translate_ui.from == app.translate_ui.to {
                ui.add_space(4.0);
                ui.label(
                RichText::new(crate::i18n::fill("Source and target language are both {} — choose a different target language.", &[&crate::i18n::say(app.translate_ui.to.label())]))
                .size(FONT_SUBTITLE)
                .color(text_secondary()),
            );
            } else if app.translate_ui.from == Lang::Auto
                && let Some(det) = app.translate_ui.detected_from
                && det == app.translate_ui.to
                && !app.translate_ui.output.is_empty()
            {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(crate::i18n::fill(
                        "Detected {} (already in target language).",
                        &[&crate::i18n::say(det.label())],
                    ))
                    .size(FONT_SUBTITLE)
                    .color(text_secondary()),
                );
            }

            if let Some(err) = &app.translate_ui.error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).size(FONT_SUBTITLE).color(ACCENT_DANGER));
            }

            if !app.translate_ui.output.is_empty() {
                ui.horizontal(|ui| {
                    section_label(ui, "Translation");
                    if app.translate_ui.from == Lang::Auto
                        && let Some(det) = app.translate_ui.detected_from
                    {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(crate::i18n::fill(
                                "Detected: {}",
                                &[&crate::i18n::say(det.label())],
                            ))
                            .size(FONT_SUBTITLE)
                            .color(accent_ink()),
                        );
                    }
                });
                super::widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            RichText::new(&app.translate_ui.output)
                                .size(FONT_ROW)
                                .color(text_primary()),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if action_button(ui, Some(IconKind::Copy), crate::i18n::say("Copy"), false)
                            .clicked()
                        {
                            ctx.copy_text(app.translate_ui.output.clone());
                            app.notify("Translation copied");
                        }
                        if app.active_doc().is_some()
                            && action_button(
                                ui,
                                Some(IconKind::TextBox),
                                crate::i18n::say("Insert as Note"),
                                true,
                            )
                            .clicked()
                        {
                            let out_text = app.translate_ui.output.clone();
                            let fs = app.tools.text_font_size;
                            if let Some(doc) = app.active_doc_mut() {
                                let p = doc.active_page;
                                doc.push_undo_snapshot(p);
                                let id = Uuid::new_v4();
                                doc.notebook.pages[p].text_boxes.push(TextBox {
                                    id,
                                    x: 24.0,
                                    y: 32.0,
                                    width: 140.0,
                                    height: 44.0,
                                    text: out_text,
                                    font_size_pt: fs,
                                    color: RgbaColor::rgb(28, 30, 36),
                                    background: Some(RgbaColor::new(245, 248, 255, 240)),
                                    ..Default::default()
                                });
                                doc.active_text_box_id = Some(id);
                                doc.dirty = true;
                                app.notify("Inserted translation on page");
                            }
                        }
                    });
                });
            }
        },
    );

    if run_translate && !app.translate_ui.source.trim().is_empty() {
        app.translate_ui.error = None;
        app.translate_ui.detected_from = None;
        let _ = app.translate_ui.service.submit(
            app.translate_ui.source.clone(),
            app.translate_ui.from,
            app.translate_ui.to,
        );
    }

    if out.done || out.cancel {
        app.translate_ui.open = false;
    }
    let _ = Color32::WHITE;
    let _ = Vec2::ZERO;
}
