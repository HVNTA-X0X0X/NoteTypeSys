//! The parts of the PDF files sheet that make new pages: numbers and room for notes, several pages on
//! a sheet, scans that can be searched, and Word.

use crate::ui::spoken::Tip as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use egui::Ui;

use super::super::state::NoteSysApp;
use super::super::widgets::{action_button, dropdown_sized, group, row, segmented, switch};
use super::{SIGNED, State, hint};
use crate::engine::pdf_layout::{self, Ruling, Sheet, Side, Stamp};
use crate::engine::pdf_searchable::{Progress, make_searchable};
use crate::engine::pdf_to_word;
use crate::ocr::Reading;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Arrange {
    #[default]
    Numbers,
    Notes,
    Sheets,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Convert {
    #[default]
    Word,
    Search,
}

pub struct More {
    arrange: Arrange,
    pub convert: Convert,
    stamp: Stamp,
    side: Side,
    room_mm: f32,
    ruling: Ruling,
    sheet: Sheet,
    paper: usize,
    frames: bool,
    pub progress: Option<Arc<Progress>>,
}

impl Default for More {
    fn default() -> Self {
        let mut texts: [String; 6] = Default::default();
        texts[4] = "{page}".into();
        Self {
            arrange: Arrange::default(),
            convert: Convert::default(),
            stamp: Stamp {
                texts,
                size_pt: 10.0,
                first: 1,
                digits: 1,
                skip_first: false,
            },
            side: Side::Right,
            room_mm: 70.0,
            ruling: Ruling::Lines,
            sheet: Sheet::Pages(2),
            paper: 0,
            frames: true,
            progress: None,
        }
    }
}

const PAPERS: [(&str, [f32; 2]); 4] = [
    ("A4", [210.0, 297.0]),
    ("A3", [297.0, 420.0]),
    ("Letter", [215.9, 279.4]),
    ("Tabloid", [279.4, 431.8]),
];

/// `name` of the open file with something added, like `Plan (numbered).pdf`.
fn named(s: &State, what: &str) -> String {
    let name = s.one.as_ref().map_or("", |one| one.source.name.as_str());
    format!("{} ({what}).pdf", name.trim_end_matches(".pdf"))
}

fn signed(ui: &mut Ui, s: &State) {
    if s.one.as_ref().is_some_and(|one| !one.signatures.is_empty()) {
        hint(ui, SIGNED);
    }
}

pub fn arrange(ui: &mut Ui, s: &mut State) {
    let Some(one) = &s.one else { return };
    let source = one.source.clone();
    let ctx = ui.ctx().clone();
    group(ui, "", "", |ui| {
        row(ui, true, crate::i18n::say("Add"), |ui| {
            let kinds = [
                (Arrange::Numbers, crate::i18n::say("Numbers and text")),
                (Arrange::Notes, crate::i18n::say("Room for notes")),
                (Arrange::Sheets, crate::i18n::say("Pages per sheet")),
            ];
            segmented(ui, &mut s.more.arrange, &kinds);
        });
    });
    match s.more.arrange {
        Arrange::Numbers => {
            let about = crate::i18n::say("{page}, {pages}, {date} and {file} are filled in.");
            let stamp = &mut s.more.stamp;
            group(ui, "", about, |ui| {
                for (r, label) in [
                    crate::i18n::say("At the top"),
                    crate::i18n::say("At the bottom"),
                ]
                .into_iter()
                .enumerate()
                {
                    row(ui, r == 0, label, |ui| {
                        // Rows fill from the right.
                        for c in (0..3).rev() {
                            let hints = [
                                crate::i18n::say("Left"),
                                crate::i18n::say("Middle"),
                                crate::i18n::say("Right"),
                            ];
                            let field = super::line_edit(&mut stamp.texts[r * 3 + c])
                                .hint_text(hints[c])
                                .desired_width(112.0);
                            ui.add(field);
                        }
                    });
                }
                row(ui, false, crate::i18n::say("First number"), |ui| {
                    ui.add(egui::DragValue::new(&mut stamp.first).range(0..=9_999_999));
                });
                row(ui, false, crate::i18n::say("Digits"), |ui| {
                    ui.add(egui::DragValue::new(&mut stamp.digits).range(1..=10))
                        .tip("6 gives 000123, as for numbered evidence");
                });
                row(ui, false, crate::i18n::say("Text size"), |ui| {
                    let size = egui::DragValue::new(&mut stamp.size_pt).range(5.0..=36.0);
                    ui.add(size.speed(0.1).max_decimals(1).suffix(" pt"));
                });
                row(
                    ui,
                    false,
                    crate::i18n::say("Leave out the first page"),
                    |ui| switch(ui, &mut stamp.skip_first),
                );
            });
            signed(ui, s);
            ui.add_space(12.0);
            let stamp = s.more.stamp.clone();
            let ready = stamp.texts.iter().any(|t| !t.trim().is_empty());
            let button = ui.add_enabled_ui(ready, |ui| {
                action_button(ui, None, crate::i18n::say("Save as…"), true)
            });
            if button.inner.clicked() {
                let name = named(s, "numbered");
                s.save(&ctx, &name, move || {
                    let bytes = pdf_layout::stamp(&source, &stamp)?;
                    Ok((
                        bytes,
                        crate::i18n::fill(
                            "Saved {}.",
                            &[&(crate::ui::count_of(source.page_count(), "page"))],
                        ),
                    ))
                });
            }
        }
        Arrange::Notes => {
            let about = crate::i18n::say("The pages get larger, and nothing on them gets smaller.");
            let more = &mut s.more;
            group(ui, "", about, |ui| {
                row(ui, true, crate::i18n::say("Where"), |ui| {
                    let sides = [
                        (Side::Right, crate::i18n::say("Right")),
                        (Side::Left, crate::i18n::say("Left")),
                        (Side::Below, crate::i18n::say("Below")),
                        (Side::Around, crate::i18n::say("All around")),
                    ];
                    segmented(ui, &mut more.side, &sides);
                });
                row(ui, false, crate::i18n::say("How much"), |ui| {
                    let size = egui::DragValue::new(&mut more.room_mm).range(10.0..=300.0);
                    ui.add(size.speed(0.5).max_decimals(0).suffix(" mm"));
                });
                row(ui, false, crate::i18n::say("Paper"), |ui| {
                    let kinds = [
                        (Ruling::Blank, crate::i18n::say("Blank")),
                        (Ruling::Lines, crate::i18n::say("Lines")),
                        (Ruling::Dots, crate::i18n::say("Dots")),
                        (Ruling::Grid, crate::i18n::say("Grid")),
                    ];
                    segmented(ui, &mut more.ruling, &kinds);
                });
            });
            signed(ui, s);
            ui.add_space(12.0);
            if action_button(ui, None, crate::i18n::say("Save as…"), true).clicked() {
                let (side, room, ruling) = (s.more.side, s.more.room_mm, s.more.ruling);
                let name = named(s, "notes");
                s.save(&ctx, &name, move || {
                    let bytes = pdf_layout::margins(&source, side, room, ruling)?;
                    Ok((
                        bytes,
                        crate::i18n::fill(
                            "Saved {}.",
                            &[&(crate::ui::count_of(source.page_count(), "page"))],
                        ),
                    ))
                });
            }
        }
        Arrange::Sheets => {
            let count = source.page_count();
            let sides = pdf_layout::sheets(count, s.more.sheet).len();
            let booklet = s.more.sheet == Sheet::Booklet;
            let sheets = sides.div_ceil(2);
            let paper = if sheets == 1 {
                crate::i18n::say("sheet")
            } else {
                crate::i18n::say("sheets")
            };
            let about = if booklet {
                crate::i18n::fill(
                    "{count} pages on {sheets} {paper} of paper. Print on both sides, flipped on the short edge, then fold.",
                    &[&count, &sheets, &paper],
                )
            } else {
                crate::i18n::fill(
                    "{count} pages become {sides}. Links and form fields are only printed.",
                    &[&count, &sides],
                )
            };
            let more = &mut s.more;
            group(ui, "", &about, |ui| {
                row(ui, true, crate::i18n::say("On each side"), |ui| {
                    let kinds = [
                        (Sheet::Pages(2), "2"),
                        (Sheet::Pages(4), "4"),
                        (Sheet::Pages(6), "6"),
                        (Sheet::Pages(9), "9"),
                        (Sheet::Booklet, crate::i18n::say("Booklet")),
                    ];
                    segmented(ui, &mut more.sheet, &kinds);
                });
                row(ui, false, crate::i18n::say("Paper"), |ui| {
                    let papers: Vec<_> = PAPERS.iter().map(|p| p.0).enumerate().collect();
                    let now = PAPERS[more.paper].0;
                    dropdown_sized(ui, "sheet_paper", now, &mut more.paper, &papers, 120.0)
                });
                row(
                    ui,
                    false,
                    crate::i18n::say("A frame around each page"),
                    |ui| switch(ui, &mut more.frames),
                );
            });
            ui.add_space(12.0);
            if action_button(ui, None, crate::i18n::say("Save as…"), true).clicked() {
                let (how, frames) = (s.more.sheet, s.more.frames);
                let paper = PAPERS[s.more.paper].1;
                let name = named(s, if booklet { "booklet" } else { "sheets" });
                s.save(&ctx, &name, move || {
                    let bytes = pdf_layout::on_sheets(&source, how, paper, frames)?;
                    Ok((
                        bytes,
                        crate::i18n::fill("Saved {}.", &[&(crate::ui::count_of(sides, "page"))]),
                    ))
                });
            }
        }
    }
}

pub fn convert(ui: &mut Ui, s: &mut State, app: &NoteSysApp) {
    let Some(one) = &s.one else { return };
    let source = one.source.clone();
    let ctx = ui.ctx().clone();
    let word = s.more.convert == Convert::Word;
    let about = if word {
        crate::i18n::say(
            "Text, headings, lists, tables and pictures can be edited in Word. Lines may break in other \
         places than in the PDF.",
        )
    } else {
        crate::i18n::say(
            "For scans. The pages look the same, but their text can be found and copied. Everything is \
         read on this computer.",
        )
    };
    group(ui, "", about, |ui| {
        row(ui, true, crate::i18n::say("Make"), |ui| {
            let kinds = [
                (Convert::Word, crate::i18n::say("A Word document")),
                (Convert::Search, crate::i18n::say("A PDF to search")),
            ];
            segmented(ui, &mut s.more.convert, &kinds);
        });
    });
    if !word {
        signed(ui, s);
    }
    ui.add_space(12.0);
    if !action_button(ui, None, crate::i18n::say("Save as…"), true).clicked() {
        return;
    }
    let progress = Arc::new(Progress::default());
    let watch = progress.clone();
    let stem = source.name.trim_end_matches(".pdf").to_owned();
    if word {
        s.save_kind(&ctx, "Word", "docx", &format!("{stem}.docx"), move || {
            let bytes = pdf_to_word::to_word(&source, &watch)?;
            Ok((bytes, crate::i18n::say("Saved a Word document.").to_owned()))
        });
    } else {
        let how = Reading {
            language: app.tools.recognition_language.clone(),
            budget_mb: app.ocr_ui.budget_mb,
            fast: false,
            words: String::new(),
        };
        s.save(&ctx, &named(s, "searchable"), move || {
            let engine = crate::ocr::engine();
            let never = Default::default();
            let (bytes, found) = make_searchable(&source, &watch, |picture, size| {
                let page = engine.recognize_page(picture, size, &how, &never);
                page.map(|p| p.spans).map_err(|e| e.to_string())
            })?;
            match (found, watch.total.load(Ordering::Relaxed)) {
                (_, 0) => Err(
                    crate::i18n::say("Every page of this PDF can be searched already").to_owned(),
                ),
                (0, _) => Err(crate::i18n::say("No text was found on the pages").to_owned()),
                (1, _) => Ok((bytes, crate::i18n::say("Read 1 page.").to_owned())),
                (n, _) => Ok((bytes, crate::i18n::fill("Read {n} pages.", &[&n]))),
            }
        });
    }
    if s.working.is_some() {
        s.more.progress = Some(progress);
    }
}

/// How far a long job is, with a way to end it.
pub fn progress(ui: &mut Ui, more: &More) {
    let Some(p) = &more.progress else { return };
    let (done, total) = (
        p.done.load(Ordering::Relaxed),
        p.total.load(Ordering::Relaxed),
    );
    let text = match total {
        0 => crate::i18n::say("Working\u{2026}").to_owned(),
        _ => crate::i18n::fill("Page {} of {total}", &[&((done + 1).min(total)), &total]),
    };
    // Until the first page is done the light keeps running, or the button would look stuck.
    let share = (done > 0 && total > 0).then(|| done as f32 / total as f32);
    let stopping = p.stop.load(Ordering::Relaxed);
    let id = egui::Id::unique("pdf_progress");
    if crate::ui::progress_button::show(ui, id, share, &text, stopping).clicked() {
        p.stop.store(true, Ordering::Relaxed);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(200));
}
