//! The parts of the PDF files sheet that make new pages: numbers and room for notes, several pages on
//! a sheet, scans that can be searched, and Word.

use crate::ui::spoken::Tip as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use egui::{RichText, Ui};

use super::super::icons::IconKind;
use super::super::nsm;
use super::super::state::NoteSysApp;
use super::super::theme::text_secondary;
use super::super::widgets::{action_button, dropdown_sized, group, row, segmented, switch};
use super::{Answer, SIGNED, State, hint};
use crate::engine::pdf_files::{self, Attachment, LabelStyle, PageLabelRange, Source};
use crate::engine::pdf_layout::{self, Ruling, Sheet, Side, Stamp, Watermark};
use crate::engine::pdf_searchable::{Progress, make_searchable};
use crate::engine::pdf_to_word;
use crate::ocr::Reading;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Arrange {
    #[default]
    Numbers,
    Watermark,
    Labels,
    Attachments,
    Straighten,
    Notes,
    Sheets,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Convert {
    #[default]
    Word,
    Text,
    Search,
}

pub struct More {
    arrange: Arrange,
    pub convert: Convert,
    stamp: Stamp,
    bates_prefix: String,
    watermark: Watermark,
    watermark_opacity_pct: f32,
    label_ranges: Vec<PageLabelRange>,
    attachments: Vec<Attachment>,
    attach_desc: String,
    deskew_max_deg: f32,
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
        let watermark = Watermark::default();
        let watermark_opacity_pct = (watermark.opacity * 100.0).round();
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
            bates_prefix: String::new(),
            watermark,
            watermark_opacity_pct,
            label_ranges: Vec::new(),
            attachments: Vec::new(),
            attach_desc: String::new(),
            deskew_max_deg: 12.0,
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

impl More {
    pub fn sync_from(&mut self, source: &Source) {
        self.label_ranges = pdf_files::page_labels(source);
        self.attachments = pdf_files::attachments(source);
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

fn arrange_label(tool: Arrange) -> &'static str {
    match tool {
        Arrange::Numbers => crate::i18n::say("Numbers and text"),
        Arrange::Watermark => crate::i18n::say("Watermark"),
        Arrange::Labels => crate::i18n::say("Page labels"),
        Arrange::Attachments => crate::i18n::say("Attachments"),
        Arrange::Straighten => crate::i18n::say("Straighten scans"),
        Arrange::Notes => crate::i18n::say("Room for notes"),
        Arrange::Sheets => crate::i18n::say("Pages per sheet"),
    }
}

fn style_label(style: LabelStyle) -> &'static str {
    match style {
        LabelStyle::Decimal => "1, 2, 3",
        LabelStyle::RomanUpper => "I, II, III",
        LabelStyle::RomanLower => "i, ii, iii",
        LabelStyle::AlphaUpper => "A, B, C",
        LabelStyle::AlphaLower => "a, b, c",
        LabelStyle::None => crate::i18n::say("Prefix only"),
    }
}

pub fn arrange(ui: &mut Ui, s: &mut State) {
    let Some(one) = &s.one else { return };
    let source = one.source.clone();
    let folder = one.folder.clone();
    let ctx = ui.ctx().clone();
    group(ui, "", "", |ui| {
        row(ui, true, crate::i18n::say("Tool"), |ui| {
            let kinds = [
                (Arrange::Numbers, arrange_label(Arrange::Numbers)),
                (Arrange::Watermark, arrange_label(Arrange::Watermark)),
                (Arrange::Labels, arrange_label(Arrange::Labels)),
                (Arrange::Attachments, arrange_label(Arrange::Attachments)),
                (Arrange::Straighten, arrange_label(Arrange::Straighten)),
                (Arrange::Notes, arrange_label(Arrange::Notes)),
                (Arrange::Sheets, arrange_label(Arrange::Sheets)),
            ];
            dropdown_sized(
                ui,
                "arrange_tool",
                arrange_label(s.more.arrange),
                &mut s.more.arrange,
                &kinds,
                220.0,
            );
        });
    });
    match s.more.arrange {
        Arrange::Numbers => {
            let about = crate::i18n::say("{page}, {pages}, {date} and {file} are filled in.");
            let more = &mut s.more;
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
                            let field = super::line_edit(&mut more.stamp.texts[r * 3 + c])
                                .hint_text(hints[c])
                                .desired_width(112.0);
                            ui.add(field);
                        }
                    });
                }
                row(ui, false, crate::i18n::say("Bates prefix"), |ui| {
                    if action_button(ui, None, crate::i18n::say("Apply Bates preset"), false)
                        .clicked()
                    {
                        more.stamp.texts[5] = format!("{}{{page}}", more.bates_prefix.trim());
                        more.stamp.digits = more.stamp.digits.max(6);
                        more.stamp.skip_first = false;
                    }
                    ui.add(
                        super::line_edit(&mut more.bates_prefix)
                            .hint_text("EX-")
                            .desired_width(120.0),
                    );
                });
                row(ui, false, crate::i18n::say("First number"), |ui| {
                    ui.add(egui::DragValue::new(&mut more.stamp.first).range(0..=9_999_999));
                });
                row(ui, false, crate::i18n::say("Digits"), |ui| {
                    ui.add(egui::DragValue::new(&mut more.stamp.digits).range(1..=10))
                        .tip("6 gives 000123, as for numbered evidence");
                });
                row(ui, false, crate::i18n::say("Text size"), |ui| {
                    let size = egui::DragValue::new(&mut more.stamp.size_pt).range(5.0..=36.0);
                    ui.add(size.speed(0.1).max_decimals(1).suffix(" pt"));
                });
                row(
                    ui,
                    false,
                    crate::i18n::say("Leave out the first page"),
                    |ui| switch(ui, &mut more.stamp.skip_first),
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
        Arrange::Watermark => {
            let about = crate::i18n::say(
                "Adds a light text mark behind or over the chosen pages. The original stays as it is.",
            );
            let more = &mut s.more;
            group(ui, "", about, |ui| {
                row(ui, true, crate::i18n::say("Text"), |ui| {
                    ui.add(
                        super::line_edit(&mut more.watermark.text)
                            .hint_text(crate::i18n::say("Confidential"))
                            .desired_width(220.0),
                    );
                });
                row(ui, false, crate::i18n::say("Angle"), |ui| {
                    let angle = egui::DragValue::new(&mut more.watermark.angle_deg)
                        .range(-180.0..=180.0)
                        .speed(1.0)
                        .max_decimals(0)
                        .suffix("°");
                    ui.add(angle);
                });
                row(ui, false, crate::i18n::say("Opacity"), |ui| {
                    let opacity = egui::DragValue::new(&mut more.watermark_opacity_pct)
                        .range(5.0..=100.0)
                        .speed(1.0)
                        .max_decimals(0)
                        .suffix(" %");
                    ui.add(opacity);
                });
                row(ui, false, crate::i18n::say("Text size"), |ui| {
                    let size = egui::DragValue::new(&mut more.watermark.size_pt)
                        .range(12.0..=140.0)
                        .speed(0.5)
                        .max_decimals(0)
                        .suffix(" pt");
                    ui.add(size);
                });
                row(ui, false, crate::i18n::say("Behind page content"), |ui| {
                    switch(ui, &mut more.watermark.behind);
                });
                row(ui, false, crate::i18n::say("Pages"), |ui| {
                    ui.add(
                        super::line_edit(&mut more.watermark.pages)
                            .hint_text(crate::i18n::say("All pages"))
                            .desired_width(180.0),
                    )
                    .tip("For example 1-3, 7");
                });
            });
            signed(ui, s);
            ui.add_space(12.0);
            let ready = !s.more.watermark.text.trim().is_empty();
            let button = ui.add_enabled_ui(ready, |ui| {
                action_button(ui, None, crate::i18n::say("Save as…"), true)
            });
            if button.inner.clicked() {
                let mut how = s.more.watermark.clone();
                how.opacity = (s.more.watermark_opacity_pct / 100.0).clamp(0.05, 1.0);
                let name = named(s, "watermarked");
                s.save(&ctx, &name, move || {
                    let bytes = pdf_layout::watermark(&source, &how)?;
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
        Arrange::Labels => {
            let count = source.page_count().max(1);
            let about = crate::i18n::say(
                "Set how page numbers appear in PDF readers, such as i, ii, A-1 or 1.",
            );
            let mut remove = None;
            let preview: String = (0..source.page_count().min(8))
                .map(|idx| pdf_files::format_page_label(&s.more.label_ranges, idx))
                .collect::<Vec<_>>()
                .join(", ");
            group(ui, "", about, |ui| {
                if s.more.label_ranges.is_empty() {
                    row(ui, true, crate::i18n::say("Preview"), |ui| {
                        ui.label(RichText::new(&preview).color(text_secondary()));
                    });
                } else {
                    let styles = [
                        (LabelStyle::Decimal, style_label(LabelStyle::Decimal)),
                        (LabelStyle::RomanUpper, style_label(LabelStyle::RomanUpper)),
                        (LabelStyle::RomanLower, style_label(LabelStyle::RomanLower)),
                        (LabelStyle::AlphaUpper, style_label(LabelStyle::AlphaUpper)),
                        (LabelStyle::AlphaLower, style_label(LabelStyle::AlphaLower)),
                        (LabelStyle::None, style_label(LabelStyle::None)),
                    ];
                    for (i, range) in s.more.label_ranges.iter_mut().enumerate() {
                        row(ui, i == 0, crate::i18n::say("Start page"), |ui| {
                            if nsm::icon_button(
                                ui,
                                ("drop_label", i),
                                IconKind::Close,
                                false,
                                nsm::ButtonSize::Sm,
                                crate::i18n::say("Remove"),
                            )
                            .clicked()
                            {
                                remove = Some(i);
                            }
                            if range.style != LabelStyle::None {
                                ui.add(
                                    egui::DragValue::new(&mut range.start_number).range(1..=9999),
                                )
                                .tip("First number");
                            }
                            ui.add(
                                super::line_edit(&mut range.prefix)
                                    .hint_text(crate::i18n::say("Prefix"))
                                    .desired_width(80.0),
                            );
                            dropdown_sized(
                                ui,
                                ("label_style", i),
                                style_label(range.style),
                                &mut range.style,
                                &styles,
                                110.0,
                            );
                            let mut page_num = (range.start_page + 1).clamp(1, count);
                            ui.add(egui::DragValue::new(&mut page_num).range(1..=count));
                            range.start_page = page_num.saturating_sub(1);
                        });
                    }
                    row(ui, false, crate::i18n::say("Preview"), |ui| {
                        ui.label(RichText::new(&preview).color(text_secondary()));
                    });
                }
            });
            if let Some(i) = remove {
                s.more.label_ranges.remove(i);
            }
            signed(ui, s);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if action_button(
                    ui,
                    Some(IconKind::Plus),
                    crate::i18n::say("Add range"),
                    false,
                )
                .clicked()
                {
                    let next = s
                        .more
                        .label_ranges
                        .iter()
                        .map(|r| r.start_page)
                        .max()
                        .map_or(0, |last| (last + 1).min(count - 1));
                    s.more.label_ranges.push(PageLabelRange {
                        start_page: next,
                        style: LabelStyle::Decimal,
                        prefix: String::new(),
                        start_number: 1,
                    });
                }
                if action_button(ui, None, crate::i18n::say("Save as…"), true).clicked() {
                    let ranges = s.more.label_ranges.clone();
                    let name = named(s, "labeled");
                    s.save(&ctx, &name, move || {
                        let bytes = pdf_files::set_page_labels(&source, &ranges)?;
                        Ok((bytes, crate::i18n::say("Saved page labels.").to_owned()))
                    });
                }
            });
        }
        Arrange::Attachments => {
            let about =
                crate::i18n::say("Attach files to a copy of this PDF. Files can be up to 64 MB.");
            let mut extract_name = None;
            let mut drop_name = None;
            group(ui, "", about, |ui| {
                if s.more.attachments.is_empty() {
                    row(ui, true, crate::i18n::say("Attachments"), |ui| {
                        ui.label(
                            RichText::new(crate::i18n::say("No attached files"))
                                .color(text_secondary()),
                        );
                    });
                } else {
                    for (i, att) in s.more.attachments.iter().enumerate() {
                        row(ui, i == 0, &att.name, |ui| {
                            if nsm::icon_button(
                                ui,
                                ("drop_att", i),
                                IconKind::Close,
                                false,
                                nsm::ButtonSize::Sm,
                                crate::i18n::say("Remove"),
                            )
                            .clicked()
                            {
                                drop_name = Some(att.name.clone());
                            }
                            if action_button(ui, None, crate::i18n::say("Extract…"), false)
                                .clicked()
                            {
                                extract_name = Some(att.name.clone());
                            }
                            ui.label(
                                RichText::new(pdf_files::size_label(att.size))
                                    .color(text_secondary()),
                            );
                        });
                    }
                }
                row(ui, false, crate::i18n::say("Description"), |ui| {
                    ui.add(
                        super::line_edit(&mut s.more.attach_desc)
                            .hint_text(crate::i18n::say("Optional"))
                            .desired_width(220.0),
                    );
                });
            });
            signed(ui, s);
            ui.add_space(12.0);
            if let Some(att_name) = extract_name {
                let mut dialog = rfd::FileDialog::new().set_file_name(&att_name);
                if !folder.as_os_str().is_empty() {
                    dialog = dialog.set_directory(&folder);
                }
                if let Some(path) = dialog.save_file() {
                    s.work(&ctx, move || {
                        let res =
                            pdf_files::extract_attachment(&source, &att_name).and_then(|bytes| {
                                crate::model::archive::write_file_atomically(&path, &bytes)?;
                                Ok(crate::i18n::fill("Saved {name}.", &[&att_name]))
                            });
                        match res {
                            Ok(said) => Answer::Done(said, path),
                            Err(e) => Answer::Failed(e),
                        }
                    });
                    return;
                }
            }
            if let Some(att_name) = drop_name {
                let name = named(s, "updated");
                let saved_name = att_name.clone();
                s.save(&ctx, &name, move || {
                    let bytes = pdf_files::remove_attachment(&source, &att_name)?;
                    Ok((bytes, crate::i18n::fill("Removed {name}.", &[&saved_name])))
                });
                return;
            }
            if action_button(
                ui,
                Some(IconKind::Plus),
                crate::i18n::say("Attach file…"),
                true,
            )
            .clicked()
                && let Some(picked) = rfd::FileDialog::new().pick_file()
            {
                let desc = s.more.attach_desc.trim().to_owned();
                let name = named(s, "with attachment");
                s.save(&ctx, &name, move || {
                    let file_name = picked
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    let size = std::fs::metadata(&picked)
                        .map_err(|e| {
                            crate::i18n::fill("“{name}” cannot be read: {e}", &[&file_name, &e])
                        })?
                        .len();
                    if size > pdf_files::MAX_ATTACHMENT_BYTES as u64 {
                        return Err(crate::i18n::fill(
                            "“{name}” is larger than 64 MB",
                            &[&file_name],
                        ));
                    }
                    let data = std::fs::read(&picked).map_err(|e| {
                        crate::i18n::fill("“{name}” cannot be read: {e}", &[&file_name, &e])
                    })?;
                    let bytes =
                        pdf_files::attach_files(&source, &[(file_name.clone(), data, desc)])?;
                    Ok((bytes, crate::i18n::fill("Attached {name}.", &[&file_name])))
                });
            }
        }
        Arrange::Straighten => {
            let about = crate::i18n::say(
                "Detects tilted scanned pages and rotates them straight. Straight pages are kept as they are.",
            );
            let more = &mut s.more;
            group(ui, "", about, |ui| {
                row(ui, true, crate::i18n::say("Maximum angle"), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut more.deskew_max_deg)
                            .range(5.0..=20.0)
                            .speed(0.5)
                            .max_decimals(0)
                            .suffix("°"),
                    );
                });
            });
            signed(ui, s);
            ui.add_space(12.0);
            if action_button(ui, None, crate::i18n::say("Save as…"), true).clicked() {
                let max_deg = s.more.deskew_max_deg;
                let name = named(s, "straightened");
                let progress = Arc::new(Progress::default());
                let watch = progress.clone();
                s.save(&ctx, &name, move || {
                    let report =
                        crate::engine::pdf_deskew::straighten_pdf_scans(&source, &watch, max_deg)?;
                    let msg = match report.pages_straightened {
                        0 => crate::i18n::say("Every page looked straight already.").to_owned(),
                        1 => crate::i18n::say("Straightened 1 page.").to_owned(),
                        n => crate::i18n::fill("Straightened {n} pages.", &[&n]),
                    };
                    Ok((report.pdf_bytes, msg))
                });
                if s.working.is_some() {
                    s.more.progress = Some(progress);
                }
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
    let text = s.more.convert == Convert::Text;
    let about = match s.more.convert {
        Convert::Word => crate::i18n::say(
            "Text, headings, lists, tables and pictures can be edited in Word. Lines may break in other \
         places than in the PDF.",
        ),
        Convert::Text => crate::i18n::say(
            "Lines and pages may break elsewhere than in the PDF. The PDF stays as it is.",
        ),
        Convert::Search => crate::i18n::say(
            "For scans. The pages look the same, but their text can be found and copied. Everything is \
         read on this computer.",
        ),
    };
    group(ui, "", about, |ui| {
        row(ui, true, crate::i18n::say("Make"), |ui| {
            let kinds = [
                (Convert::Word, crate::i18n::say("A Word document")),
                (Convert::Text, crate::i18n::say("A text document")),
                (Convert::Search, crate::i18n::say("A PDF to search")),
            ];
            segmented(ui, &mut s.more.convert, &kinds);
        });
    });
    if s.more.convert == Convert::Search {
        signed(ui, s);
    }
    ui.add_space(12.0);
    let button = if text {
        crate::i18n::say("Open")
    } else {
        crate::i18n::say("Save as…")
    };
    if !action_button(ui, None, button, true).clicked() {
        return;
    }
    if text {
        crate::ui::pdf_as_text::from_source(source);
        s.open = false;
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
