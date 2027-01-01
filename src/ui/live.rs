//! Editing one notebook together in the local network: the sheet that starts it, and what goes
//! back and forth while it runs.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::RichText;
use uuid::Uuid;

use super::icons::IconKind;
use super::nsm::{self, ButtonVariant};
use super::state::{NoteSysApp, OpenDocument};
use super::theme::{line_edit, text_secondary};
use super::widgets::section_label;
use crate::engine::live::{Patch, Shared};
use crate::engine::live_net::{self, Event, Net, Wake};
use crate::model::archive;

/// How often changes go out while someone writes.
const TICK: Duration = Duration::from_millis(120);
/// The largest change that is read. A whole notebook may be larger.
const MAX_PATCH: u64 = 256 * 1024 * 1024;

const BOOK: u8 = 0;
const PATCH: u8 = 1;
const GOT: u8 = 2;
const FILE: u8 = 3;
const PEOPLE: u8 = 4;

struct Running {
    net: Net,
    host: bool,
    code: String,
    /// `None` until the notebook has arrived.
    shared: Option<Shared>,
    notebook: Uuid,
    people: BTreeMap<u32, String>,
    /// The names that the host told.
    others: Vec<String>,
    files: HashSet<String>,
    at: Instant,
}

#[derive(Default)]
pub struct Live {
    pub open: bool,
    name: String,
    code: String,
    address: String,
    error: String,
    joining: Option<mpsc::Receiver<Result<Net, String>>>,
    running: Option<Running>,
}

fn pack(patch: &Patch) -> Option<Vec<u8>> {
    let mut out = flate2::write::DeflateEncoder::new(vec![PATCH], flate2::Compression::fast());
    out.write_all(&serde_json::to_vec(patch).ok()?).ok()?;
    out.finish().ok()
}

fn unpack(body: &[u8]) -> Option<Patch> {
    let mut plain = Vec::new();
    flate2::read::DeflateDecoder::new(body)
        .take(MAX_PATCH)
        .read_to_end(&mut plain)
        .ok()?;
    serde_json::from_slice::<Patch>(&plain).ok()?.checked()
}

/// A file that came with a notebook: a plain name, never a path.
fn unpack_file(body: &[u8]) -> Option<(String, Vec<u8>)> {
    let (len, rest) = body.split_first()?;
    let (name, bytes) = rest.split_at_checked(usize::from(*len))?;
    let name = std::str::from_utf8(name).ok()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let good = !name.is_empty() && !name.starts_with('.') && name.chars().all(plain);
    good.then(|| (name.to_owned(), bytes.to_vec()))
}

fn file_names(doc: &OpenDocument) -> HashSet<String> {
    doc.assets.files.keys().cloned().collect()
}

impl Running {
    fn new(net: Net, host: bool, code: String) -> Self {
        Self {
            net,
            host,
            code,
            shared: None,
            notebook: Uuid::nil(),
            people: BTreeMap::new(),
            others: Vec::new(),
            files: HashSet::new(),
            at: Instant::now(),
        }
    }

    /// Sends what was changed here.
    fn send_changes(&mut self, doc: &mut OpenDocument) {
        let Some(shared) = &mut self.shared else {
            return;
        };
        let active = doc.active_page;
        let Some(patch) = shared.local(&mut doc.notebook, active) else {
            return;
        };
        // A picture arrives before the page that shows it.
        for (name, bytes) in doc.assets.files.iter() {
            let Ok(len) = u8::try_from(name.len()) else {
                continue;
            };
            if self.files.insert(name.clone()) {
                let message = [&[FILE, len], name.as_bytes(), bytes].concat();
                self.net.send(None, message);
            }
        }
        if let Some(message) = pack(&patch) {
            self.net.send(None, message);
        }
    }

    fn take_in(&mut self, body: &[u8], doc: &mut OpenDocument) -> Option<()> {
        let patch = unpack(body)?;
        let page = doc.notebook.pages.get(doc.active_page).map(|p| p.id);
        let count = doc.notebook.pages.len();
        for i in self.shared.as_mut()?.remote(&patch, &mut doc.notebook) {
            doc.invalidate_quadtree(i);
        }
        doc.undo.follow(&patch);
        let now = page.and_then(|id| doc.notebook.pages.iter().position(|p| p.id == id));
        if now != Some(doc.active_page) || count != doc.notebook.pages.len() {
            doc.quadtrees = vec![None; doc.notebook.pages.len()];
            doc.lasso.clear();
            doc.go_to_page(now.unwrap_or(doc.active_page));
        }
        doc.dirty = true;
        Some(())
    }

    /// Everyone's name goes to everyone.
    fn tell_people(&self, own: &str) {
        let names: Vec<&str> = std::iter::once(own)
            .chain(self.people.values().map(String::as_str))
            .collect();
        if let Ok(json) = serde_json::to_vec(&names) {
            self.net.send(None, [&[PEOPLE], &json[..]].concat());
        }
    }

    fn names(&self) -> Vec<String> {
        if self.host {
            self.people.values().cloned().collect()
        } else {
            self.others.clone()
        }
    }
}

impl Live {
    fn own_name(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            crate::i18n::say("Guest").into()
        } else {
            name.into()
        }
    }

    pub fn show(&mut self) {
        self.open = true;
        if self.name.is_empty() {
            self.name = std::env::var("USERNAME").unwrap_or_default();
        }
    }

    /// The names of the others in this notebook, or `None` when it is not shared right now.
    pub fn in_notebook(&self, id: Uuid) -> Option<Vec<String>> {
        let r = self.running.as_ref()?;
        (r.shared.is_some() && r.notebook == id).then(|| r.names())
    }
}

fn wake(ctx: &egui::Context) -> Wake {
    let ctx = ctx.clone();
    Arc::new(move || ctx.request_repaint())
}

fn start(app: &mut NoteSysApp, ctx: &egui::Context) -> Result<(), String> {
    let name = app.live.own_name();
    let doc = app
        .active_doc_mut()
        .ok_or(crate::i18n::say("Open a notebook first."))?;
    if !doc.unhydrated_pages.is_empty() {
        return Err(
            crate::i18n::say("This notebook is still loading. Try again in a moment.").into(),
        );
    }
    let code = live_net::new_code()?;
    let mut run = Running::new(Net::host(&code, &name, wake(ctx))?, true, code);
    run.shared = Some(Shared::new(&mut doc.notebook, true));
    run.notebook = doc.notebook.id;
    run.files = file_names(doc);
    app.live.running = Some(run);
    Ok(())
}

fn join(app: &mut NoteSysApp, ctx: &egui::Context) {
    let me = &mut app.live;
    let (code, address, name) = (me.code.clone(), me.address.clone(), me.own_name());
    let (tx, rx) = mpsc::channel();
    let wake = wake(ctx);
    std::thread::spawn(move || {
        let _ = tx.send(Net::join(&code, &address, &name, wake.clone()));
        wake();
    });
    me.error.clear();
    me.joining = Some(rx);
}

/// Called every frame, also when the window is hidden.
pub fn tick(app: &mut NoteSysApp, ctx: &egui::Context) {
    if let Some(rx) = &app.live.joining
        && let Ok(done) = rx.try_recv()
    {
        app.live.joining = None;
        match done {
            Ok(net) => app.live.running = Some(Running::new(net, false, String::new())),
            Err(e) => app.live.error = crate::i18n::heard(&e).into_owned(),
        }
    }
    let Some(mut run) = app.live.running.take() else {
        return;
    };
    let own = app.live.own_name();
    let mut messages = Vec::new();
    while let Some(e) = run.net.next() {
        messages.push(e);
    }
    let known = |d: &OpenDocument| d.notebook.id == run.notebook;
    let mut place = app.open_docs.iter().position(known);
    if run.shared.is_some() && place.is_none() {
        app.notify("The shared notebook was closed. Editing together has ended.");
        return;
    }
    let due = run.at.elapsed() >= TICK;
    if (due || !messages.is_empty())
        && let Some(i) = place
    {
        run.at = Instant::now();
        run.send_changes(&mut app.open_docs[i]);
    }
    for event in messages {
        match event {
            Event::Joined(id, name) => {
                if run.host {
                    let Some(doc) = place.and_then(|i| app.open_docs.get_mut(i)) else {
                        continue;
                    };
                    let keys: Vec<String> = doc.assets.files.keys().cloned().collect();
                    for k in keys {
                        doc.assets.files.materialize_lazy(&k);
                    }
                    let book = archive::encode_notesysnote(&doc.notebook, &doc.assets);
                    match book {
                        Ok(b) => run.net.send(Some(id), [&[BOOK], &b[..]].concat()),
                        Err(e) => app.notify(crate::i18n::fill(
                            "The notebook could not be sent: {e}",
                            &[&e],
                        )),
                    }
                    app.notify(crate::i18n::fill("{name} joined", &[&name]));
                    run.people.insert(id, name);
                    run.tell_people(&own);
                }
            }
            Event::OtherVersion => app.notify(crate::i18n::say(live_net::OTHER_VERSION)),
            Event::Left(id) => {
                if !run.host {
                    let end = crate::i18n::say(
                        "Editing together has ended. The notebook stays in your library.",
                    );
                    app.notify(if run.shared.is_some() {
                        end
                    } else {
                        crate::i18n::say("The connection broke off.")
                    });
                    return;
                }
                if let Some(name) = run.people.remove(&id) {
                    app.notify(crate::i18n::fill("{name} left", &[&name]));
                    run.tell_people(&own);
                }
            }
            Event::Said(id, message) => {
                let Some((&kind, body)) = message.split_first() else {
                    continue;
                };
                let doc = place.and_then(|i| app.open_docs.get_mut(i));
                match (kind, doc) {
                    (PATCH, Some(doc)) => {
                        if run.take_in(body, doc).is_none() {
                            // Better to stop than to go apart without a word.
                            app.notify(
                                "The notebooks no longer match. Editing together has ended.",
                            );
                            return;
                        }
                        if run.host {
                            run.net.send(Some(id), vec![GOT]);
                            for other in run.people.keys().filter(|o| **o != id) {
                                run.net.send(Some(*other), message.clone());
                            }
                        }
                    }
                    (GOT, _) if !run.host => {
                        if let Some(s) = &mut run.shared {
                            s.confirmed();
                        }
                    }
                    (FILE, Some(doc)) => {
                        if let Some((name, bytes)) = unpack_file(body)
                            && run.files.insert(name.clone())
                            && !doc.assets.files.contains_key(&name)
                        {
                            doc.assets.files.insert(name, bytes);
                            for other in run.people.keys().filter(|o| run.host && **o != id) {
                                run.net.send(Some(*other), message.clone());
                            }
                        }
                    }
                    (PEOPLE, _) if !run.host => {
                        let names: Vec<String> = serde_json::from_slice(body).unwrap_or_default();
                        run.others = names.into_iter().take(9).collect();
                        if let Some(i) = run.others.iter().skip(1).position(|n| *n == own) {
                            run.others.remove(i + 1);
                        }
                    }
                    (BOOK, None) if !run.host => match archive::decode_notesysnote(body) {
                        Ok((mut nb, assets)) => {
                            // A copy of one's own: it never replaces a notebook in the library.
                            nb.id = Uuid::new_v4();
                            nb.folder_id = None;
                            nb.trashed = false;
                            run.notebook = nb.id;
                            app.create_and_open_notebook(nb, assets);
                            place = app
                                .open_docs
                                .iter()
                                .position(|d| d.notebook.id == run.notebook);
                            let Some(i) = place else { return };
                            let doc = &mut app.open_docs[i];
                            run.shared = Some(Shared::new(&mut doc.notebook, false));
                            run.files = file_names(doc);
                            app.live.open = false;
                        }
                        Err(e) => {
                            app.live.error =
                                crate::i18n::fill("The notebook could not be read: {e}", &[&e]);
                            return;
                        }
                    },
                    // Also what was sent before the notebook itself, which has it already.
                    _ => {}
                }
            }
        }
    }
    if !run.people.is_empty() || !run.host {
        ctx.request_repaint_after(TICK);
    }
    app.live.running = Some(run);
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.live.open {
        return;
    }
    let title = app.active_doc().map(|d| d.notebook.title.clone());
    let title = title.filter(|_| app.screen == super::state::AppScreen::Workspace);
    let (mut begin, mut enter, mut stop, mut close) = (false, false, false, false);
    let ((), closed) = super::surfaces::nsm_modal_shell(ctx, "edit together", 400.0, |ui| {
        let me = &mut app.live;
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::i18n::say("Edit Together"))
                    .size(17.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = nsm::button(
                    ui,
                    crate::i18n::say("live done"),
                    None,
                    crate::i18n::say("Done"),
                    ButtonVariant::Ghost,
                    28.0,
                )
                .clicked();
            });
        });
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.label(RichText::new(text).size(12.0).color(text_secondary()));
        };
        if let Some(run) = &me.running {
            if run.host {
                note(
                    ui,
                    crate::i18n::say(
                        "On the other computer, choose New, then Join a Shared Notebook, and type this code:",
                    ),
                );
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new(&run.code).monospace().size(28.0).strong());
                    note(ui, &crate::i18n::fill("Address: {}", &[&run.net.addr]));
                    ui.add_space(8.0);
                });
            }
            let names = run.names();
            section_label(ui, "In this notebook");
            if names.is_empty() {
                note(ui, crate::i18n::say("Nobody else yet."));
            }
            for name in names {
                ui.label(name);
            }
            stop = nsm::button(
                ui,
                crate::i18n::say("live stop"),
                None,
                crate::i18n::say("Stop"),
                ButtonVariant::Danger,
                36.0,
            )
            .clicked();
            return;
        }
        note(
            ui,
            crate::i18n::say(
                "For computers in the same network. Everything is encrypted with the code and nothing goes over the internet.",
            ),
        );
        ui.horizontal(|ui| {
            ui.label(crate::i18n::say("Your name"));
            ui.add(line_edit(&mut me.name).char_limit(40).desired_width(200.0));
        });
        if let Some(title) = &title {
            section_label(ui, "Share");
            let label = crate::i18n::fill(
                "Share “{}”",
                &[&(title.chars().take(28).collect::<String>())],
            );
            begin = nsm::button(
                ui,
                crate::i18n::say("live share"),
                Some(IconKind::People),
                &label,
                ButtonVariant::Primary,
                36.0,
            )
            .clicked();
        }
        section_label(ui, "Join");
        ui.horizontal(|ui| {
            ui.label(crate::i18n::say("Code"));
            ui.add(
                line_edit(&mut me.code)
                    .hint_text("7KQ2M-XR9TD")
                    .char_limit(16)
                    .desired_width(130.0),
            );
            ui.add(
                line_edit(&mut me.address)
                    .hint_text(crate::i18n::say("Address (optional)"))
                    .char_limit(64)
                    .desired_width(150.0),
            );
        });
        if me.joining.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::say("Connecting\u{2026}"));
            });
        } else {
            let ready = live_net::read_code(&me.code).is_some();
            ui.add_enabled_ui(ready, |ui| {
                enter = nsm::button(
                    ui,
                    crate::i18n::say("live join"),
                    None,
                    crate::i18n::say("Join"),
                    ButtonVariant::Secondary,
                    36.0,
                )
                .clicked();
            });
        }
        if !me.error.is_empty() {
            ui.label(RichText::new(&me.error).color(super::theme::ACCENT_DANGER));
        }
    });
    if begin {
        app.live.error = start(app, ctx).err().unwrap_or_default();
    }
    if enter {
        join(app, ctx);
    }
    if stop {
        app.live.running = None;
    }
    if closed || close {
        app.live.open = false;
    }
}

#[cfg(test)]
mod tests;
