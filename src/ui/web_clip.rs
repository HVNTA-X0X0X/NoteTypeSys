//! "Save a web page": a readable copy of an article as a page in Knowledge, with its pictures.

use crate::ui::spoken::Tip as _;
use std::sync::{Arc, Mutex};

use egui::RichText;

use super::icons::IconKind;
use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::{ACCENT_DANGER, text_secondary};
use super::widgets::{action_button, group, row, settings_sheet, switch};
use crate::engine::knowledge_vault::{SOURCE, add_markdown_page};
use crate::engine::web_clipper::{self, Archive, Clip};

/// The page under which clips are collected.
const SHELF: &str = "Web clips";

type Slot = Arc<Mutex<Option<Result<Clip, String>>>>;

pub struct WebClip {
    url: String,
    pictures: bool,
    asked: Option<Slot>,
    problem: String,
    fresh: bool,
}

/// Selected words go into the clipboard, because a link from a page must not write notes by itself.
const BROWSER_BUTTON: &str = "javascript:(()=>{const q=String(getSelection());\
    if(q&&navigator.clipboard)navigator.clipboard.writeText('> '+q+'\\n'+location.href);\
    location.href='notesys://clip?url='+encodeURIComponent(location.href)})()";

/// Open the sheet. An address in the clipboard is filled in, but nothing is fetched yet.
pub fn open(app: &mut NoteSysApp, url: Option<&str>) {
    let copied = || {
        let text = arboard::Clipboard::new().ok()?.get_text().ok()?;
        (text.contains("://") && text.len() < 4000).then_some(text)
    };
    let url = url
        .map(str::to_owned)
        .or_else(copied)
        .and_then(|u| web_clipper::web_address(&u))
        .unwrap_or_default();
    app.web_clip = Some(WebClip {
        url,
        pictures: true,
        asked: None,
        problem: String::new(),
        fresh: true,
    });
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if let Some(mut me) = app.web_clip.take()
        && sheet(ctx, app, &mut me)
    {
        app.web_clip = Some(me);
    }
}

/// Returns whether the sheet stays open.
fn sheet(ctx: &egui::Context, app: &mut NoteSysApp, me: &mut WebClip) -> bool {
    if let Some(slot) = &me.asked
        && let Some(answer) = slot.lock().ok().and_then(|mut s| s.take())
    {
        me.asked = None;
        match answer {
            Ok(clip) => {
                keep(app, &clip);
                return false;
            }
            Err(e) => me.problem = crate::i18n::heard(&e).into_owned(),
        }
    }
    let waiting = me.asked.is_some();
    let address = web_clipper::web_address(&me.url);
    let mut save = false;
    let mut file = None;
    let mut archive = None;
    let out = settings_sheet(
        ctx,
        "web_clip",
        "Save a web page",
        "Cancel",
        560.0,
        640.0,
        |ui| {
            ui.label(
                RichText::new(crate::i18n::say(
                    "You get the article as a page in Knowledge, without menus and advertising. It \
                 stays on this computer and can be read offline.",
                ))
                .color(text_secondary()),
            );
            group(ui, "", "", |ui| {
                row(ui, true, crate::i18n::say("Address"), |ui| {
                    let field = ui.add_enabled(
                        !waiting,
                        super::theme::line_edit(&mut me.url)
                            .hint_text("https://\u{2026}")
                            .desired_width(380.0),
                    );
                    if std::mem::take(&mut me.fresh) {
                        field.request_focus();
                    }
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    save |= field.lost_focus() && enter && address.is_some();
                });
                row(ui, false, crate::i18n::say("Keep the pictures"), |ui| {
                    switch(ui, &mut me.pictures);
                });
            });
            if !me.problem.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&me.problem).color(ACCENT_DANGER));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!waiting && address.is_some(), |ui| {
                    let label = if waiting {
                        "Saving\u{2026}"
                    } else {
                        crate::i18n::say("Save page")
                    };
                    save |= action_button(ui, None, label, true).clicked();
                });
                ui.add_enabled_ui(!waiting, |ui| {
                    if action_button(
                        ui,
                        Some(IconKind::Import),
                        crate::i18n::say("From a saved file\u{2026}"),
                        false,
                    )
                    .tip("For pages that need a sign-in: save them in the browser with Ctrl+S")
                    .clicked()
                    {
                        file = rfd::FileDialog::new()
                            .add_filter(crate::i18n::say("Web page"), &["html", "htm"])
                            .pick_file();
                    }
                });
            });
            ui.add_space(6.0);
            let about = crate::i18n::say(
                "Make a new bookmark in your browser and paste this as its address. A click on it sends the page you are on to NoteTypeSys. Words that you selected are copied with their address.",
            );
            group(ui, "Button for your browser", about, |ui| {
                row(ui, true, crate::i18n::say("Save to NoteTypeSys"), |ui| {
                    if action_button(
                        ui,
                        Some(IconKind::Copy),
                        crate::i18n::say("Copy button"),
                        false,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(BROWSER_BUTTON.into());
                    }
                });
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(address.is_some(), |ui| {
            group(
                ui,
                "Public archives",
                "These open in your browser, where the archive may ask you to show that you are \
                 not a robot. Everyone can read what is saved there, and the archive decides how \
                 long it is kept. Your own copy does not depend on it.",
                |ui| {
                    row(ui, true, "archive.is", |ui| {
                        if action_button(ui, None, crate::i18n::say("Save there"), false).clicked() {
                            archive = Some(Archive::SaveToday);
                        }
                        if action_button(ui, None, crate::i18n::say("Find copies"), false).clicked() {
                            archive = Some(Archive::FindToday);
                        }
                    });
                    row(ui, false, crate::i18n::say("Wayback Machine"), |ui| {
                        if action_button(ui, None, crate::i18n::say("Save there"), false).clicked() {
                            archive = Some(Archive::SaveWayback);
                        }
                    });
                },
            );
        });
        },
    );
    if let (Some(a), Some(url)) = (archive, &address) {
        super::cloud_page::open_url(&a.address(url));
    }
    let pictures = me.pictures;
    let work: Option<Box<dyn FnOnce() -> Result<Clip, String> + Send>> = if let Some(path) = file {
        let url = address.unwrap_or_default();
        Some(Box::new(move || {
            let bytes = std::fs::read(&path)
                .map_err(|e| crate::i18n::fill("The file cannot be read: {e}", &[&e]))?;
            let html = web_clipper::decode_page(&bytes, None);
            let from = Some(url).filter(|u| !u.is_empty());
            let from = from
                .or_else(|| web_clipper::saved_from(&html))
                .unwrap_or_default();
            web_clipper::make(&from, &html, pictures, false)
        }))
    } else if save
        && !waiting
        && let Some(url) = address
    {
        Some(Box::new(move || web_clipper::fetch(&url, pictures)))
    } else {
        None
    };
    if let Some(work) = work {
        me.problem.clear();
        let slot: Slot = Arc::default();
        me.asked = Some(slot.clone());
        let ctx = ctx.clone();
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            let answer = work();
            if let Ok(mut s) = slot.lock() {
                *s = Some(answer);
            }
            ctx.request_repaint();
        });
    }
    !(out.done || out.cancel)
}

fn keep(app: &mut NoteSysApp, clip: &Clip) {
    let ks = &mut app.knowledge_space;
    let shelf = ks
        .notes
        .iter()
        .find(|n| !n.trashed && n.parent_id.is_none() && n.title == SHELF)
        .map(|n| n.id)
        .unwrap_or_else(|| add_markdown_page(ks, SHELF, "", None));
    let id = add_markdown_page(ks, &clip.title, &clip.markdown, Some(shelf));
    super::knowledge_panes::open_page(ks, id);
    app.screen = AppScreen::Library;
    app.library_ui.section = LibrarySection::Knowledge;
    app.notify(match clip.missing {
        0 => crate::i18n::say("Page saved").to_owned(),
        1 => crate::i18n::say("Page saved. One picture could not be fetched and is a link")
            .to_owned(),
        n => crate::i18n::fill(
            "Page saved. {n} pictures could not be fetched and are links",
            &[&n],
        ),
    });
}

/// Entries in a page's menu for a page that came from the web. Returns whether one was chosen.
pub fn source_menu(
    ui: &mut egui::Ui,
    note: &crate::engine::knowledge_standalone::KnowledgeNote,
) -> bool {
    let Some(url) = note
        .properties
        .get(SOURCE)
        .and_then(|s| web_clipper::web_address(s))
    else {
        return false;
    };
    let mut open = None;
    if ui.button(crate::i18n::say("Open the original")).clicked() {
        open = Some(url.clone());
    }
    ui.menu_button(crate::i18n::say("Archive"), |ui| {
        for (label, a) in [
            (
                crate::i18n::say("Find copies on archive.is"),
                Archive::FindToday,
            ),
            (crate::i18n::say("Save on archive.is"), Archive::SaveToday),
            (
                crate::i18n::say("Save on the Wayback Machine"),
                Archive::SaveWayback,
            ),
        ] {
            if ui.button(label).clicked() {
                open = Some(a.address(&url));
            }
        }
    });
    ui.separator();
    if let Some(u) = &open {
        super::cloud_page::open_url(u);
    }
    open.is_some()
}

/// Copy a link that opens this app at a page of Knowledge, or at a paragraph in it.
pub fn copy_link(ctx: &egui::Context, page: uuid::Uuid, block: Option<uuid::Uuid>) {
    ctx.copy_text(crate::engine::win_shell::knowledge_uri(page, block));
    // The first link is the moment from which Windows has to know who opens them.
    crate::engine::job_pool::JobPool::global().spawn_background(|| {
        if let Err(e) = crate::engine::win_shell::register_links() {
            log_warn!("links", "could not register notesys:// links: {e}");
        }
    });
}
