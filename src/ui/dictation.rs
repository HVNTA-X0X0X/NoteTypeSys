//! Dictation: the bar that shows what is being understood, the settings page with the speech
//! models, and writing down recordings.

use crate::ui::spoken::Tip as _;
use std::sync::Arc;

use egui::{Align, Align2, Layout, Margin, Pos2, Rect, RichText, Sense, Ui, Vec2};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::{AppScreen, NoteSysApp};
use super::theme::{accent_color, accent_ink, text_muted, text_primary, text_secondary};
use super::widgets::{action_button, action_button_colored, dropdown_sized, group, row, switch};
use crate::engine::stt::models::{Download, SpeechModel};
use crate::engine::stt::prefs::{self, Prefs};
use crate::engine::stt::{self, Reading, SttConfig, SttError, SttEvent, SttPhase};

/// Work that goes on while the window is used.
#[derive(Default)]
pub struct DictationUi {
    /// What has been understood of the sentence that is being said.
    pub heard: String,
    download: Option<Arc<Download>>,
    /// Recordings that are being written down: notebook, recording, job.
    readings: Vec<(Uuid, Uuid, Arc<Reading>)>,
    /// Text for the field that has the cursor, taken by the next frame.
    pub typed: Option<String>,
    microphones: Option<Vec<String>>,
    words: Option<String>,
}

/// Languages offered besides "Automatic".
const LANGUAGES: [(&str, &str); 26] = [
    ("de", "German"),
    ("en", "English"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("cs", "Czech"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("ro", "Romanian"),
    ("bg", "Bulgarian"),
    ("el", "Greek"),
    ("da", "Danish"),
    ("sv", "Swedish"),
    ("no", "Norwegian"),
    ("fi", "Finnish"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("ru", "Russian"),
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
];

impl NoteSysApp {
    fn speech_config(&self) -> SttConfig {
        let spoken = &self.tools.recognition_language;
        let spoken = spoken.split(['-', '_']).next().unwrap_or("en");
        SttConfig::from_prefs(&spoken.to_ascii_lowercase())
    }

    /// Start to listen, or stop and put down what was said.
    pub fn toggle_dictation(&mut self) {
        if self.stt.is_active() {
            self.stt.stop();
            return;
        }
        // Both need the microphone.
        if self.audio.is_recording() {
            self.finish_recording();
        }
        self.dictation.heard.clear();
        match self.stt.start(self.speech_config()) {
            Ok(()) => {}
            Err(SttError::NoBackend) => {
                self.overlays_ui.settings_open = true;
                self.overlays_ui.settings_page = super::settings::SettingsPage::Dictation;
                self.notify("Choose a speech model first");
            }
            Err(e) => self.notify(crate::i18n::fill("Dictation did not start: {e}", &[&e])),
        }
    }

    /// Take what the background work has finished. Called once a frame.
    pub fn poll_dictation(&mut self) {
        for event in self.stt.poll_events() {
            match event {
                SttEvent::Partial(text) => self.dictation.heard = text,
                SttEvent::Final(text) => {
                    self.save_prefs(|p| p.remember(&text));
                    if self.screen == AppScreen::Workspace {
                        self.insert_dictated_text(&text);
                    } else {
                        self.dictation.typed = Some(text);
                    }
                }
                SttEvent::Error(e) => self.notify(crate::i18n::fill("Dictation: {e}", &[&e])),
                SttEvent::Stopped => self.dictation.heard.clear(),
            }
        }
        if let Some(d) = &self.dictation.download
            && let Some(result) = d.result()
        {
            let model = d.model;
            self.dictation.download = None;
            match result {
                Ok(()) => {
                    self.save_prefs(|p| p.model = Some(model));
                    self.notify(crate::i18n::fill(
                        "{} is ready",
                        &[&crate::i18n::say(model.label())],
                    ));
                }
                Err(e) => self.notify(e),
            }
        }
        let done: Vec<_> = self
            .dictation
            .readings
            .iter()
            .filter_map(|(doc, clip, job)| Some((*doc, *clip, job.result()?)))
            .collect();
        for (doc, clip, result) in done {
            self.dictation.readings.retain(|r| r.1 != clip);
            match result {
                Ok(cues) if cues.is_empty() => self.notify("No speech in this recording"),
                Ok(cues) => self.attach_transcript(doc, clip, &cues),
                Err(e) => self.notify(crate::i18n::fill(
                    "The recording was not written down: {e}",
                    &[&e],
                )),
            }
        }
    }

    fn attach_transcript(
        &mut self,
        doc: Uuid,
        clip: Uuid,
        cues: &[crate::engine::transcript::Cue],
    ) {
        let Some(doc) = self.open_docs.iter_mut().find(|d| d.notebook.id == doc) else {
            self.notify("The notebook was closed before its recording was written down");
            return;
        };
        if !doc.notebook.audio_clips.iter().any(|c| c.id == clip) {
            return;
        }
        match serde_json::to_vec(cues) {
            Ok(bytes) => {
                let name = crate::engine::transcript::asset_name(clip);
                doc.assets.files.insert(name, bytes);
                doc.notebook.touch();
                doc.dirty = true;
                self.notify("The recording is written down");
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    /// Write down a recording of the open notebook, with times.
    pub fn write_down_clip(&mut self, clip: Uuid, ctx: &egui::Context) {
        if self.reading_share(clip).is_some() {
            return;
        }
        if prefs::prefs().ready_model().is_none() {
            self.overlays_ui.settings_open = true;
            self.overlays_ui.settings_page = super::settings::SettingsPage::Dictation;
            self.notify("Choose a speech model first");
            return;
        }
        let cfg = self.speech_config();
        let Some(doc) = self.active_doc_mut() else {
            return;
        };
        let id = doc.notebook.id;
        let sound = doc.sound_of(clip).map(|s| s.to_vec());
        let Some(sound) = sound else {
            self.notify("The recording is missing from this notebook");
            return;
        };
        let ctx = ctx.clone();
        let job = Reading::start(sound, cfg, move || ctx.request_repaint());
        self.dictation.readings.push((id, clip, job));
    }

    /// How much of a recording is written down, while that is going on.
    pub fn reading_share(&self, clip: Uuid) -> Option<f32> {
        let found = self.dictation.readings.iter().find(|r| r.1 == clip);
        found.map(|r| r.2.share())
    }

    pub fn stop_reading(&self, clip: Uuid) {
        if let Some(r) = self.dictation.readings.iter().find(|r| r.1 == clip) {
            r.2.cancel();
        }
    }

    fn save_prefs(&mut self, edit: impl FnOnce(&mut Prefs)) {
        if let Err(e) = prefs::change(edit) {
            self.notify(crate::i18n::fill(
                "Dictation settings were not saved: {e}",
                &[&e],
            ));
        }
    }

    /// Type dictated text where the cursor is, or offer it on the clipboard when it is nowhere.
    pub fn type_dictated(&mut self, ctx: &egui::Context, events: &mut Vec<egui::Event>) {
        let Some(text) = self.dictation.typed.take() else {
            return;
        };
        if ctx.memory(|m| m.focused()).is_some() {
            events.push(egui::Event::Paste(text));
        } else {
            ctx.copy_text(text);
            self.notify("Copied what you said: there was no cursor to type at");
        }
    }
}

/// The bar at the bottom of the window while someone is dictating.
pub fn show_bar(ctx: &egui::Context, app: &mut NoteSysApp) {
    let st = app.stt.status();
    let shown = super::motion::tween(
        ctx,
        egui::Id::unique("dictation_bar_in"),
        f32::from(u8::from(st.is_active())),
        0.18,
        super::motion::EASE,
    );
    if shown < 0.01 || !st.is_active() {
        return;
    }
    let screen = ctx.content_rect();
    let width = (screen.width() - 48.0).min(560.0);
    let mut stop = false;
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Area::new(egui::Id::unique("dictation_bar"))
        .order(egui::Order::Foreground)
        .anchor(
            Align2::CENTER_BOTTOM,
            Vec2::new(0.0, -28.0 + 12.0 * (1.0 - shown)),
        )
        .show(ctx, |ui| {
            ui.set_opacity(shown);
            super::surfaces::frame(
                ui,
                20,
                super::surfaces::Elevation::Popover,
                Margin::symmetric(16, 12),
                |ui| {
                    ui.set_width(width - 32.0);
                    ui.horizontal(|ui| {
                        ui.set_height(32.0);
                        meter(ui, &st.levels, st.speech_detected);
                        let s = st.elapsed_ms / 1000;
                        ui.label(
                            RichText::new(format!("{}:{:02}", s / 60, s % 60))
                                .size(13.0)
                                .family(super::theme::mono_family())
                                .color(text_secondary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if st.phase == SttPhase::Listening {
                                stop = action_button(ui, None, crate::i18n::say("Done"), true)
                                    .tip("Ctrl+Shift+M")
                                    .clicked();
                            }
                            cancel |= action_button(ui, None, crate::i18n::say("Cancel"), false)
                                .tip("Esc")
                                .clicked();
                            ui.label(
                                RichText::new(match (st.phase, st.loading) {
                                    (SttPhase::Transcribing, _) => {
                                        crate::i18n::say("Finishing\u{2026}")
                                    }
                                    (_, true) => crate::i18n::say("Getting ready, you can speak"),
                                    _ => "",
                                })
                                .size(12.0)
                                .color(text_muted()),
                            );
                        });
                    });
                    if !app.dictation.heard.is_empty() {
                        ui.add_space(4.0);
                        newest_lines(ui, &app.dictation.heard, width - 32.0);
                    }
                },
            );
        });
    if cancel {
        app.stt.cancel();
    } else if stop {
        app.stt.stop();
    }
}

/// The last lines of `text`; the beginning scrolls away.
fn newest_lines(ui: &mut Ui, text: &str, width: f32) {
    let font = egui::FontId::proportional(15.0);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, text_primary(), width);
    let line = galley.rows.first().map_or(20.0, |r| r.height());
    let shown = galley.size().y.min(line * 3.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, shown), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    let at = Pos2::new(rect.left(), rect.bottom() - galley.size().y);
    ui.painter_at(rect).galley(at, galley, text_primary());
}

fn meter(ui: &mut Ui, levels: &[f32], speaking: bool) {
    let (w, gap) = (3.0, 2.0);
    let size = Vec2::new(levels.len() as f32 * (w + gap), 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let color = if speaking { accent_ink() } else { text_muted() };
    for (i, level) in levels.iter().enumerate() {
        let c = Pos2::new(
            rect.left() + w * 0.5 + i as f32 * (w + gap),
            rect.center().y,
        );
        let bar = Rect::from_center_size(c, Vec2::new(w, 3.0 + level * 20.0));
        ui.painter().rect_filled(bar, 1.5, color);
    }
}

fn megabytes(bytes: u64) -> String {
    crate::i18n::fill("{} MB", &[&(bytes.div_ceil(1_000_000))])
}

pub fn settings_page(ui: &mut Ui, app: &mut NoteSysApp) {
    let now = prefs::prefs();
    let mut next = now.clone();
    let ready = now.ready_model();
    group(
        ui,
        "Speech model",
        "Everything you say is understood on this computer. The internet is only used once, to download a model.",
        |ui| {
            for (i, model) in SpeechModel::ALL.into_iter().enumerate() {
                model_row(ui, app, model, i == 0, ready == Some(model), &mut next);
            }
        },
    );
    group(ui, "Listening", "", |ui| {
        row(ui, true, crate::i18n::say("Dictate (Ctrl+Shift+M)"), |ui| {
            let on = app.stt.is_active();
            let label = if on {
                crate::i18n::say("Stop")
            } else {
                crate::i18n::say("Start")
            };
            if action_button(ui, Some(IconKind::Mic), label, !on && ready.is_some()).clicked() {
                app.toggle_dictation();
            }
        });
        row(ui, false, crate::i18n::say("Microphone"), |ui| {
            let all = app
                .dictation
                .microphones
                .get_or_insert_with(stt::capture::microphones);
            let mut items: Vec<(usize, &str)> = vec![(0, crate::i18n::say("Chosen in Windows"))];
            items.extend(all.iter().enumerate().map(|(i, n)| (i + 1, n.as_str())));
            let mut at = next
                .microphone
                .as_ref()
                .and_then(|m| all.iter().position(|n| n == m))
                .map_or(0, |i| i + 1);
            let label = items[at].1;
            if dropdown_sized(ui, "dictation_mic", label, &mut at, &items, 220.0) {
                next.microphone = at.checked_sub(1).map(|i| all[i].clone());
            }
        });
        row(ui, false, crate::i18n::say("Language"), |ui| {
            // Parakeet hears the language by itself and takes no hint.
            if ready == Some(SpeechModel::Parakeet) {
                ui.label(RichText::new(crate::i18n::say("Automatic")).color(text_secondary()));
                return;
            }
            let mut items = vec![("", crate::i18n::say("Automatic"))];
            items.extend(LANGUAGES.map(|(code, name)| (code, crate::i18n::say(name))));
            let mut at = items.iter().position(|l| l.0 == next.language).unwrap_or(0);
            let names: Vec<(usize, &str)> =
                items.iter().enumerate().map(|(i, l)| (i, l.1)).collect();
            if dropdown_sized(ui, "dictation_lang", items[at].1, &mut at, &names, 160.0) {
                next.language = items[at].0.to_owned();
            }
        });
    });
    group(
        ui,
        "Text",
        "Names and special terms are spelled the way you write them here. Separate them with commas.",
        |ui| {
            row(ui, true, crate::i18n::say("Leave out filler words"), |ui| {
                switch(ui, &mut next.remove_fillers);
            });
            row(ui, false, crate::i18n::say("Names and terms"), |ui| {
                let words = app
                    .dictation
                    .words
                    .get_or_insert_with(|| now.custom_words.join(", "));
                let field = ui.add(
                    super::theme::line_edit(words)
                        .hint_text("NoteTypeSys, Matura")
                        .desired_width(240.0),
                );
                if field.lost_focus() {
                    next.custom_words = words
                        .split(',')
                        .map(|w| w.trim().to_owned())
                        .filter(|w| !w.is_empty())
                        .collect();
                }
            });
        },
    );
    if !now.recent.is_empty() {
        group(ui, "Recent", "", |ui| {
            for (i, said) in now.recent.iter().take(6).enumerate() {
                ui.push_id(i, |ui| {
                    row(
                        ui,
                        i == 0,
                        &crate::i18n::Said::said(&said.at, "%d.%m. %H:%M"),
                        |ui| {
                            if action_button(ui, None, crate::i18n::say("Copy"), false).clicked() {
                                ui.ctx().copy_text(said.text.clone());
                                app.notify("Copied");
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&said.text).size(13.0).color(text_secondary()),
                                )
                                .truncate(),
                            )
                            .tip(&said.text);
                        },
                    );
                });
            }
            row(ui, false, "", |ui| {
                if action_button(ui, None, crate::i18n::say("Clear"), false).clicked() {
                    next.recent.clear();
                }
            });
        });
    }
    if next != now {
        app.save_prefs(|p| *p = next);
    }
}

fn model_row(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    model: SpeechModel,
    first: bool,
    chosen: bool,
    next: &mut Prefs,
) {
    let there = model.installed();
    let loading = app
        .dictation
        .download
        .as_ref()
        .filter(|d| d.model == model)
        .cloned();
    let mut notes = Vec::new();
    if model == SpeechModel::Parakeet {
        notes.push(crate::i18n::say("Best").to_owned());
    }
    if model.size() > 0 {
        notes.push(megabytes(model.size()));
    }
    super::widgets::detail_row(
        ui,
        first,
        crate::i18n::say(model.label()),
        &notes.join(" \u{b7} "),
        crate::i18n::say(model.details()),
        |ui| {
            if let Some(d) = loading {
                if action_button(ui, None, crate::i18n::say("Stop"), false).clicked() {
                    d.cancel();
                }
                ui.label(
                    RichText::new(format!("{:.0} %", d.share() * 100.0))
                        .size(12.5)
                        .color(text_secondary()),
                )
                .tip(crate::i18n::fill(
                    "{} of {}",
                    &[&(megabytes(d.received())), &(megabytes(d.total))],
                ));
                super::widgets::progress_ring(ui, d.share(), 22.0, accent_color());
                return;
            }
            if !there {
                let free = app.dictation.download.is_none();
                let get = ui.add_enabled_ui(free, |ui| {
                    action_button(
                        ui,
                        None,
                        crate::i18n::say("Download"),
                        model == SpeechModel::Parakeet,
                    )
                });
                if get.inner.clicked() {
                    let ctx = ui.ctx().clone();
                    app.dictation.download =
                        Some(Download::start(model, move || ctx.request_repaint()));
                }
                return;
            }
            if chosen {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                super::icons::paint_icon(ui.painter(), r, IconKind::Check, accent_ink());
                ui.label(
                    RichText::new(crate::i18n::say("In use"))
                        .size(13.0)
                        .color(text_secondary()),
                );
            } else if action_button(ui, None, crate::i18n::say("Use"), false).clicked() {
                next.model = Some(model);
            }
            if model.size() > 0 && !app.stt.is_active() {
                delete_button(ui, app, model);
            }
        },
    );
}

/// Asks once more in place, because the download can be large.
fn delete_button(ui: &mut Ui, app: &mut NoteSysApp, model: SpeechModel) {
    let id = ui.scope_id().with("delete_asked");
    if !ui.data(|d| d.get_temp(id).unwrap_or(false)) {
        if super::icons::dark_icon_button(
            ui,
            IconKind::Trash,
            false,
            crate::i18n::say("Delete the download"),
            28.0,
        )
        .clicked()
        {
            ui.data_mut(|d| d.insert_temp(id, true));
        }
        return;
    }
    let sure = action_button_colored(ui, None, crate::i18n::say("Delete"), false, true);
    if sure.clicked() {
        stt::unload();
        if let Err(e) = model.remove() {
            app.notify(e);
        }
    }
    if sure.clicked() || sure.clicked_elsewhere() {
        ui.data_mut(|d| d.insert_temp(id, false));
    }
}
