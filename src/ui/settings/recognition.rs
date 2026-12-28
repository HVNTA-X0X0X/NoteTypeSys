//! Settings > Editing > Text recognition: what reads handwriting, pictures and formulas.

use egui::Ui;

use super::SettingsPage;
use crate::ocr::Pack;
use crate::ui::state::NoteSysApp;
use crate::ui::widgets::{action_button, check_row, detail_row, group, nav_row, row, value};
use crate::ui::{nsm, theme::*};

/// Languages offered for handwriting recognition ("Auto Detect" first), as in the GPUI build.
const RECOGNITION_LANGUAGES: &[&str] = &[
    "Auto Detect",
    "All Installed Scripts (Multi-Language)",
    "English (US)",
    "English (UK)",
    "Deutsch",
    "Français",
    "Español",
    "Italiano",
    "Português (Brasil)",
    "Português (Portugal)",
    "Nederlands",
    "Polski",
    "Svenska",
    "Dansk",
    "Suomi",
    "Norsk",
    "Čeština",
    "Română",
    "Magyar",
    "Türkçe",
    "Tiếng Việt (Vietnamese)",
    "Bahasa Indonesia (Indonesian)",
    "Català (Catalan)",
    "Hrvatski (Croatian)",
    "中文 (Chinese)",
    "日本語 (Japanese)",
    "한국어 (Korean)",
    "Русский (Russian)",
    "Українська (Ukrainian)",
    "Български (Bulgarian)",
    "Српски (Serbian)",
    "Ελληνικά (Greek)",
    "العربية (Arabic)",
    "فارسی (Persian)",
    "اردو (Urdu)",
    "हिन्दी (Hindi)",
    "मराठी (Marathi)",
    "नेपाली (Nepali)",
    "संस्कृतम् (Sanskrit)",
    "தமிழ் (Tamil)",
    "తెలుగు (Telugu)",
    "ไทย (Thai)",
];

pub(super) fn language(ui: &mut Ui, app: &mut NoteSysApp) {
    let about = crate::i18n::say(
        "The language your handwriting is written in. It is used to search and understand your notes.",
    );
    group(ui, "", about, |ui| {
        for (i, lang) in RECOGNITION_LANGUAGES.iter().enumerate() {
            if check_row(
                ui,
                i == 0,
                crate::i18n::say(lang),
                app.tools.recognition_language == *lang,
            ) {
                app.tools.recognition_language = (*lang).to_owned();
            }
        }
    });
}

/// Fetches something in the background. What it returns is shown when it is done.
fn fetch(
    app: &mut NoteSysApp,
    ctx: &egui::Context,
    done: String,
    task: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    let ctx = ctx.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    app.ocr_ui.download_rx = Some(rx);
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let _ = tx.send(task().map(|()| done));
        ctx.request_repaint();
    });
}

const PACKS: [(Pack, &str, &str); 5] = [
    (
        Pack::Print,
        "Print",
        "Finds the lines on a page and reads print in 50 languages. The others build on it.",
    ),
    (
        Pack::Handwriting,
        "Handwriting",
        "English handwriting that is hard to read. Other languages are read less well.",
    ),
    (
        Pack::Formulas,
        "Formulas",
        "Printed and handwritten formulas, as LaTeX.",
    ),
    (
        Pack::Scripts,
        "More scripts",
        "Korean, Cyrillic, Greek, Arabic, Hindi, Thai, Tamil and Telugu.",
    ),
    (
        Pack::Photos,
        "Photos",
        "Flattens curved and creased pages before they are read.",
    ),
];

pub(super) fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    let dir = crate::ocr::folder();
    let busy = app.ocr_ui.download_rx.is_some();
    let ctx = ui.ctx().clone();
    let ready = Pack::Print.is_there(&dir);
    let about = crate::i18n::say(
        "Text is recognized on this computer, and only when you ask for it. The internet is only used to download what reads it.",
    );
    group(ui, "Reading", about, |ui| {
        let language = app.tools.recognition_language.clone();
        if nav_row(
            ui,
            true,
            crate::i18n::say("Handwriting language"),
            &language,
        ) {
            app.overlays_ui.settings_page = SettingsPage::Language;
        }
        row(ui, false, crate::i18n::say("Reads with"), |ui| {
            value(
                ui,
                if ready {
                    "FusionCore"
                } else {
                    crate::i18n::say("Windows. Download \u{201c}Print\u{201d} for FusionCore")
                },
            );
        });
        row(ui, false, crate::i18n::say("Memory"), |ui| {
            let sizes = [(256, "256 MB"), (560, "560 MB"), (1500, "1.5 GB")];
            nsm::button_group(ui, "set_ocr_budget", &mut app.ocr_ui.budget_mb, &sizes);
        });
    });
    let about =
        crate::i18n::say("Each one is downloaded once and only takes memory while it reads.");
    group(ui, "FusionCore", about, |ui| {
        for (i, (pack, name, about)) in PACKS.into_iter().enumerate() {
            let (name, about) = (crate::i18n::say(name), crate::i18n::say(about));
            detail_row(
                ui,
                i == 0,
                name,
                &crate::i18n::fill("{} MB", &[&pack.megabytes()]),
                about,
                |ui| {
                    if pack.is_there(&dir) {
                        ui.label(
                            egui::RichText::new(crate::i18n::say("Installed"))
                                .size(FONT_ROW)
                                .color(status_success_text()),
                        );
                        return;
                    }
                    let label = if busy {
                        crate::i18n::say("Wait\u{2026}")
                    } else {
                        crate::i18n::say("Download")
                    };
                    let get = ui.add_enabled_ui(!busy, |ui| action_button(ui, None, label, false));
                    if get.inner.clicked() {
                        let dir = dir.clone();
                        fetch(
                            app,
                            &ctx,
                            crate::i18n::fill("{name} is ready", &[&name]),
                            move || {
                                Pack::Print.download(&dir)?;
                                pack.download(&dir)
                            },
                        );
                    }
                },
            );
        }
        row(ui, false, crate::i18n::say("Folder"), |ui| {
            if action_button(ui, None, crate::i18n::say("Show"), false).clicked() {
                super::open_folder(&dir);
            }
            value(ui, &dir.display().to_string());
        });
    });
}
