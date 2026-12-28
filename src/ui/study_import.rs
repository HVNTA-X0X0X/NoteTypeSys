//! Two ways to bring a course into the app: its outline becomes a calendar, and the captions of a
//! video become a page.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use std::sync::{Arc, Mutex};

use egui::{Align, Layout, RichText, Ui};

use super::icons::IconKind;
use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::{accent_color, text_muted, text_primary, text_secondary};
use super::widgets::{action_button, group, menu_divider, row, settings_sheet, switch};
use crate::engine::knowledge_standalone::KnowledgeSection;
use crate::engine::syllabus::{self, Syllabus};
use crate::engine::{pdf_text, video_notes};

type Title = Arc<Mutex<Option<Result<String, String>>>>;

#[derive(Default)]
pub struct StudyImport {
    outline: Option<Outline>,
    video: Option<Video>,
}

#[derive(Default)]
struct Outline {
    text: String,
    read: Syllabus,
    on: Vec<bool>,
    /// The entries are shown instead of the text.
    review: bool,
    problem: String,
}

#[derive(Default)]
struct Video {
    url: String,
    title: String,
    captions: String,
    problem: String,
    /// The title that is being asked for.
    asked: Option<Title>,
}

pub fn open_outline(app: &mut NoteSysApp) {
    app.study_import.outline = Some(Outline::default());
}

pub fn open_video(app: &mut NoteSysApp) {
    app.study_import.video = Some(Video::default());
}

fn text_of(path: &std::path::Path) -> Result<String, String> {
    let bytes = crate::model::import_safety::read_bounded(
        std::fs::File::open(path).map_err(|e| e.to_string())?,
        64 * 1024 * 1024,
        crate::i18n::say("The file"),
    )?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let text = match ext.as_str() {
        "pdf" => pdf_text::text_of_file(bytes)?,
        "docx" => crate::engine::docx::from_docx(&bytes)?.0,
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    };
    if text.trim().is_empty() {
        return Err(crate::i18n::say(
            "There is no text in this file. A scan has to be recognised first.",
        )
        .into());
    }
    Ok(text)
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if let Some(mut me) = app.study_import.outline.take()
        && outline_sheet(ctx, app, &mut me)
    {
        app.study_import.outline = Some(me);
    }
    if let Some(mut me) = app.study_import.video.take()
        && video_sheet(ctx, app, &mut me)
    {
        app.study_import.video = Some(me);
    }
}

fn problem(ui: &mut Ui, text: &str) {
    if !text.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(text).color(super::theme::ACCENT_DANGER));
    }
}

// ---- course outline -------------------------------------------------------------------------

/// Returns whether the sheet stays open.
fn outline_sheet(ctx: &egui::Context, app: &mut NoteSysApp, me: &mut Outline) -> bool {
    let today = chrono::Local::now().date_naive();
    let mut add = false;
    let out = settings_sheet(
        ctx,
        "syllabus",
        "Course to calendar",
        "Cancel",
        640.0,
        720.0,
        |ui| {
            if me.review {
                review(ui, me, &mut add);
                return;
            }
            ui.label(
            RichText::new(
                crate::i18n::say("Choose the outline of a course, or paste it. Classes, exams and deadlines are read \
                 from it, and you check them before anything is added."),
            )
            .color(text_secondary()),
        );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if action_button(
                    ui,
                    Some(IconKind::Import),
                    crate::i18n::say("Choose a file\u{2026}"),
                    false,
                )
                .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter(
                            crate::i18n::say("Course outline"),
                            &["pdf", "docx", "txt", "md"],
                        )
                        .pick_file()
                {
                    me.problem.clear();
                    match text_of(&path) {
                        Ok(t) => me.text = t,
                        Err(e) => me.problem = crate::i18n::heard(&e).into_owned(),
                    }
                }
                if let Some(doc) = app.active_doc()
                    && action_button(ui, None, crate::i18n::say("Take the open notebook"), false)
                        .clicked()
                {
                    let mut text = doc.notebook.flow_text.clone();
                    for p in &doc.notebook.pages {
                        text.push('\n');
                        text.push_str(&pdf_text::lines(&p.pdf_text_spans));
                        for t in &p.text_boxes {
                            text.push('\n');
                            text.push_str(&t.text);
                        }
                    }
                    me.text = text;
                }
            });
            problem(ui, &me.problem);
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("syllabus_text")
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.add(
                    egui::TextEdit::multiline(&mut me.text)
                        .desired_width(f32::INFINITY)
                        .desired_rows(16)
                        .hint_text(
                            crate::i18n::say("Biology 101\nMon, Wed 10:00-11:15 Room 204\nMidterm: March 12, 10:00\n\
                             Essay due April 3"),
                        ),
                );
                });
            ui.add_space(10.0);
            ui.add_enabled_ui(!me.text.trim().is_empty(), |ui| {
                if action_button(ui, None, crate::i18n::say("Find dates"), true).clicked() {
                    me.read = syllabus::read(&me.text, today);
                    me.on = vec![true; me.read.entries.len()];
                    me.review = !me.read.entries.is_empty();
                    me.problem = if me.review {
                        String::new()
                    } else {
                        crate::i18n::say("No dates or class times were found in this text").into()
                    };
                }
            });
        },
    );
    if add {
        let name = match me.read.course.trim() {
            "" => crate::i18n::say("Course"),
            n => n,
        };
        let ks = &mut app.knowledge_space;
        let calendar = super::calendar::calendar_named(ks, name, None);
        let mut n = 0;
        for (e, _) in me.read.entries.iter().zip(&me.on).filter(|(_, on)| **on) {
            let mut event = e.event.clone();
            event.category_id = calendar;
            // Reading the same outline again does not double anything.
            let there = ks.events.iter().any(|have| {
                have.category_id == calendar
                    && have.title == event.title
                    && have.date == event.date
                    && have.start_min == event.start_min
            });
            if !there {
                ks.events.push(event);
                n += 1;
            }
        }
        ks.dirty = true;
        ks.active_section = KnowledgeSection::Calendar;
        app.screen = AppScreen::Library;
        app.library_ui.section = LibrarySection::Knowledge;
        app.notify(match n {
            0 => crate::i18n::fill("Everything is in {name} already", &[&name]),
            1 => crate::i18n::fill("1 event added to {name}", &[&name]),
            n => crate::i18n::fill("{n} events added to {name}", &[&n, &name]),
        });
        return false;
    }
    !(out.done || out.cancel)
}

fn review(ui: &mut Ui, me: &mut Outline, add: &mut bool) {
    let n = me.on.iter().filter(|on| **on).count();
    group(ui, "", "", |ui| {
        row(ui, true, crate::i18n::say("Calendar"), |ui| {
            ui.add(
                super::theme::line_edit(&mut me.read.course)
                    .hint_text(crate::i18n::say("Course"))
                    .desired_width(300.0),
            );
        });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(n > 0, |ui| {
            let label = if n == 1 {
                crate::i18n::say("Add 1 event").to_owned()
            } else {
                crate::i18n::fill("Add {n} events", &[&n])
            };
            *add = action_button(ui, None, &label, true).clicked();
        });
        if action_button(ui, None, crate::i18n::say("Back to the text"), false).clicked() {
            me.review = false;
        }
    });
    group(
        ui,
        "Found",
        "Point at an entry to see the line it was read from.",
        |ui| {
            for (i, (e, on)) in me.read.entries.iter_mut().zip(&mut me.on).enumerate() {
                if i > 0 {
                    menu_divider(ui);
                }
                ui.push_id(i, |ui| {
                    let r = ui.horizontal(|ui| {
                        ui.set_height(44.0);
                        switch(ui, on);
                        ui.add(
                            super::theme::line_edit(&mut e.event.title)
                                .frame(egui::Frame::NONE)
                                .text_color(if *on { text_primary() } else { text_muted() })
                                .desired_width(ui.available_width() - 260.0),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(when(e)).size(12.5).color(text_secondary()));
                            super::widgets::status_pill(
                                ui,
                                crate::i18n::say(e.kind.label()),
                                accent_color(),
                            );
                        });
                    });
                    r.response.tip(&e.line);
                });
            }
        },
    );
}

fn when(e: &syllabus::Entry) -> String {
    let ev = &e.event;
    let day = chrono::NaiveDate::parse_from_str(&ev.date, "%Y-%m-%d")
        .map_or_else(|_| ev.date.clone(), |d| d.said("%a %d.%m."));
    let clock = |m: u16| format!("{}:{:02}", m / 60, m % 60);
    if ev.repeat_days != 0 {
        let names = [
            crate::i18n::say("Mon"),
            crate::i18n::say("Tue"),
            crate::i18n::say("Wed"),
            crate::i18n::say("Thu"),
            crate::i18n::say("Fri"),
            crate::i18n::say("Sat"),
            crate::i18n::say("Sun"),
        ];
        let days: Vec<&str> = (0..7)
            .filter(|i| ev.repeat_days & (1 << i) != 0)
            .map(|i| names[i])
            .collect();
        return format!(
            "{} {}\u{2013}{}",
            days.join(" "),
            clock(ev.start_min),
            clock(ev.end_min)
        );
    }
    if ev.all_day {
        day
    } else {
        format!("{day} {}", clock(ev.start_min))
    }
}

// ---- video ----------------------------------------------------------------------------------

/// Ask YouTube for the title of a video. Only the address of the video is sent.
fn ask_title(ctx: &egui::Context, url: &str) -> Title {
    let slot = Title::default();
    let Some(id) = video_notes::youtube_id(url).map(str::to_owned) else {
        return slot;
    };
    let (out, ctx) = (Arc::clone(&slot), ctx.clone());
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let address = format!(
            "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D{id}"
        );
        let res = crate::cloud::http::default_client()
            .send(&crate::cloud::http::HttpRequest::get(address))
            .and_then(|r| r.checked())
            .map_err(|e| e.to_string())
            .and_then(|r| {
                serde_json::from_str::<serde_json::Value>(&r.text())
                    .ok()
                    .and_then(|v| v["title"].as_str().map(str::to_owned))
                    .ok_or_else(|| crate::i18n::say("YouTube did not say what the video is called").into())
            });
        if let Ok(mut s) = out.lock() {
            *s = Some(res);
        }
        ctx.request_repaint();
    });
    slot
}

fn video_sheet(ctx: &egui::Context, app: &mut NoteSysApp, me: &mut Video) -> bool {
    let mut add = false;
    let mut ready = None;
    if let Some(slot) = &me.asked
        && let Some(answer) = slot.lock().ok().and_then(|mut s| s.take())
    {
        // Without a title the page is made all the same.
        ready = Some(answer.unwrap_or_else(|_| "Video".into()));
    }
    let waiting = me.asked.is_some() && ready.is_none();
    let out = settings_sheet(
        ctx,
        "video_notes",
        "Notes from a video",
        "Cancel",
        600.0,
        680.0,
        |ui| {
            ui.label(
            RichText::new(
                crate::i18n::say("On YouTube, open the description and choose \"Show transcript\". Copy it and paste \
                 it here. You get a page with the main points, and every time leads to its moment."),
            )
            .color(text_secondary()),
        );
            group(ui, "", "", |ui| {
                row(ui, true, crate::i18n::say("Link"), |ui| {
                    ui.add(
                        super::theme::line_edit(&mut me.url)
                            .hint_text("https://youtu.be/\u{2026}")
                            .desired_width(360.0),
                    );
                });
                row(ui, false, crate::i18n::say("Title"), |ui| {
                    ui.add(
                        super::theme::line_edit(&mut me.title)
                            .hint_text(if video_notes::youtube_id(&me.url).is_some() {
                                crate::i18n::say("Taken from YouTube")
                            } else {
                                crate::i18n::say("Name of the page")
                            })
                            .desired_width(360.0),
                    );
                });
            });
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("video_captions")
                .max_height(300.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut me.captions)
                            .desired_width(f32::INFINITY)
                            .desired_rows(12)
                            .hint_text(crate::i18n::say(
                                "0:00\nWelcome back\n0:05\nToday we look at osmosis",
                            )),
                    );
                });
            problem(ui, &me.problem);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!waiting && !me.captions.trim().is_empty(), |ui| {
                    let label = if waiting {
                        crate::i18n::say("One moment\u{2026}")
                    } else {
                        crate::i18n::say("Make a page")
                    };
                    add = action_button(ui, None, label, true).clicked();
                });
                if action_button(
                    ui,
                    Some(IconKind::Import),
                    crate::i18n::say("Captions from a file\u{2026}"),
                    false,
                )
                .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter(crate::i18n::say("Captions"), &["srt", "vtt", "txt"])
                        .pick_file()
                {
                    match text_of(&path) {
                        Ok(t) => me.captions = t,
                        Err(e) => me.problem = crate::i18n::heard(&e).into_owned(),
                    }
                }
            });
        },
    );
    if add {
        me.problem.clear();
        if let Err(e) = video_notes::captions(&me.captions) {
            me.problem = e;
        } else if !me.title.trim().is_empty() {
            ready = Some(me.title.trim().to_owned());
        } else if video_notes::youtube_id(&me.url).is_some() {
            me.asked = Some(ask_title(ctx, &me.url));
        } else {
            ready = Some("Video".into());
        }
    }
    if let Some(title) = ready
        && let Ok(cues) = video_notes::captions(&me.captions)
    {
        let today = chrono::Local::now().date_naive();
        let md = video_notes::page(&title, &me.url, &cues, today);
        let ks = &mut app.knowledge_space;
        let id = crate::engine::knowledge_vault::add_markdown_page(ks, &title, &md, None);
        super::knowledge_panes::open_page(ks, id);
        app.screen = AppScreen::Library;
        app.library_ui.section = LibrarySection::Knowledge;
        return false;
    }
    !(out.done || out.cancel)
}
