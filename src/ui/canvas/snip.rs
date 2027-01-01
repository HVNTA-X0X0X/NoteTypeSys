//! Snip: drag a box over any page and what is inside can be copied, as text or as a picture.
//!
//! Printed PDF text is taken as it is written in the file. Everything else, handwriting included, is
//! read from the picture by the local text recognition. Nothing leaves the computer.

use crate::i18n::Said as _;
use std::cell::Cell;
use std::sync::mpsc;

use egui::{Color32, ColorImage, Context, Id, Margin, Pos2, Rect, RichText, vec2};
use uuid::Uuid;

use crate::engine::knowledge_standalone::{
    KnowledgeNote, KnowledgeSpace, KnowledgeTask, NotionBlock, NotionBlockKind,
};
use crate::model::archive::NotebookAssets;
use crate::model::document::{Notebook, Page};
use crate::model::ink::{Aabb, PageImage, TextBox};
use crate::ui::icons::{IconKind, dark_icon_button};
use crate::ui::state::NoteSysApp;
use crate::ui::theme::{accent_color, accent_ink, text_muted};
use crate::ui::{motion, surfaces, widgets};

/// The picture is made this wide where the page allows it: enough for small print.
const WIDTH_PX: f32 = 1400.0;

enum Said {
    Picture(image::RgbImage),
    Text(Result<String, String>),
}

pub struct Snip {
    notebook: Uuid,
    page: usize,
    page_id: Uuid,
    rect: [f32; 4],
    /// Where the box was painted last.
    on_screen: Cell<Option<Rect>>,
    picture: Option<image::RgbImage>,
    text: String,
    math: bool,
    reading: bool,
    /// Why there is no text.
    note: String,
    /// The text goes on to the translator as soon as it is there.
    translate: bool,
    said: mpsc::Receiver<Said>,
}

/// A line of printed text while it is put together.
struct Line {
    band: [f32; 4],
    /// Letters, or words where the file does not say where their letters are: left, right, text.
    bits: Vec<(f32, f32, String)>,
}

/// The text of the PDF inside `rect`, a line at a time, and where each part of it is.
pub(super) fn printed_text(page: &Page, rect: [f32; 4]) -> (Vec<String>, Vec<[f32; 4]>) {
    let mut lines: Vec<Line> = Vec::new();
    let mut quads: Vec<[f32; 4]> = Vec::new();
    for sp in page.pdf_text_spans.iter() {
        let chars: Vec<char> = sp.text.chars().collect();
        let high = match sp.height_mm {
            h if h > 0.0 => h,
            _ => (sp.font_size_pt * 0.3527).max(2.5),
        };
        let middle = sp.y_mm + high * 0.5;
        if chars.is_empty() || middle < rect[1] || middle > rect[3] {
            continue;
        }
        let bits: Vec<(f32, f32, String)> = if sp.offsets_mm.len() == chars.len() + 1 {
            let at = |i: usize| sp.x_mm + sp.offsets_mm[i];
            let all = chars.iter().enumerate();
            all.map(|(i, c)| (at(i), at(i + 1).max(at(i)), c.to_string()))
                .filter(|(a, b, _)| (rect[0]..=rect[2]).contains(&((a + b) * 0.5)))
                .collect()
        } else {
            let wide = match sp.width_mm {
                w if w > 0.0 => w,
                _ => (chars.len() as f32 * high * 0.55).max(3.0),
            };
            let (a, b) = (sp.x_mm, sp.x_mm + wide);
            let text = sp.text.trim().to_owned();
            let hit = a <= rect[2] && b >= rect[0];
            hit.then_some((a, b, text)).into_iter().collect()
        };
        let mut inked = bits.iter().filter(|b| !b.2.trim().is_empty());
        let Some(first) = inked.next() else {
            continue;
        };
        let right = inked.next_back().map_or(first.1, |b| b.1);
        let quad = [first.0, sp.y_mm, right.max(first.0 + 1.0), sp.y_mm + high];
        quads.push(quad);
        // Symbols in another font come after the line they stand in. A second column does not
        // belong to it: it is too far away.
        let near = high * 2.0;
        let line = lines.iter_mut().rev().find(|l| {
            let within = (l.band[1]..=l.band[3]).contains(&middle);
            within && quad[0] <= l.band[2] + near && quad[2] >= l.band[0] - near
        });
        match line {
            Some(l) => {
                l.band[0] = l.band[0].min(quad[0]);
                l.band[2] = l.band[2].max(quad[2]);
                l.bits.extend(bits);
            }
            None => lines.push(Line { band: quad, bits }),
        }
    }
    let text = lines.into_iter().map(|mut l| {
        l.bits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let space = (l.band[3] - l.band[1]) * 0.14;
        let mut out = String::new();
        let mut end = f32::MAX;
        for (left, right, bit) in l.bits {
            if left - end > space || bit.trim().is_empty() {
                out.push(' ');
            }
            if !bit.trim().is_empty() {
                out.push_str(&bit);
                end = right;
            } else {
                end = f32::MAX;
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    });
    (text.collect(), quads)
}

fn touch(a: [f32; 4], b: [f32; 4]) -> bool {
    a[2] >= b[0] && a[0] <= b[2] && a[3] >= b[1] && a[1] <= b[3]
}

/// Printed formulas fall apart into scraps: such a box is better read as a picture.
fn is_formula(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let scraps = lines.iter().filter(|l| l.chars().count() <= 6).count();
    lines.len() >= 3 && scraps * 3 >= lines.len() * 2
}

/// Whether something in `rect` can only be read from the picture.
fn needs_eyes(page: &Page, rect: [f32; 4]) -> bool {
    let hit = |b: Aabb| touch([b.min_x, b.min_y, b.max_x, b.max_y], rect);
    page.strokes.iter().any(|s| hit(s.aabb))
        || page.images.iter().any(|i| hit(i.aabb()))
        || page.text_boxes.iter().any(|t| hit(t.aabb()))
        || page.sticky_notes.iter().any(|n| hit(n.aabb()))
}

/// Cuts `rect` out of page `page` of the document in tab `tab` and starts to read it.
pub(super) fn start(ctx: &Context, app: &mut NoteSysApp, tab: usize, page: usize, rect: [f32; 4]) {
    begin(ctx, app, tab, page, rect, false);
}

/// Translates what is in `rect`: printed text at once, scans, pictures and handwriting after they
/// have been read.
pub(super) fn translate(
    ctx: &Context,
    app: &mut NoteSysApp,
    tab: usize,
    page: usize,
    rect: [f32; 4],
) {
    app.text_select.snip = None;
    begin(ctx, app, tab, page, rect, true);
}

fn begin(
    ctx: &Context,
    app: &mut NoteSysApp,
    tab: usize,
    page: usize,
    rect: [f32; 4],
    translate: bool,
) {
    let Some(doc) = app.open_docs.get(tab) else {
        return;
    };
    let Some(pg) = doc.notebook.pages.get(page) else {
        return;
    };
    let (page_w, page_h) = pg.effective_dimensions_mm();
    let rect = [
        rect[0].clamp(0.0, page_w),
        rect[1].clamp(0.0, page_h),
        rect[2].clamp(0.0, page_w),
        rect[3].clamp(0.0, page_h),
    ];
    let mut text = String::new();
    if !needs_eyes(pg, rect) {
        text = printed_text(pg, rect).0.join("\n");
    }
    let page_id = pg.id;
    // A second look at the same box, in the way that was chosen; a new box decides by itself.
    let again = app.text_select.snip.as_ref();
    let math = match again.filter(|s| s.page_id == page_id && s.rect == rect) {
        Some(s) => s.math,
        None => !translate && is_formula(&text),
    };
    let read = text.is_empty() || math;
    let said = look(
        ctx,
        &doc.notebook,
        &doc.assets,
        page,
        rect,
        &app.tools.recognition_language,
        read.then_some(math),
    );
    app.text_select.snip = Some(Snip {
        notebook: doc.notebook.id,
        page,
        page_id,
        rect,
        on_screen: Cell::new(None),
        picture: None,
        text,
        math,
        reading: read,
        note: String::new(),
        translate,
        said,
    });
}

/// Draws the page elsewhere, cuts the box out and reads it (`Some(as a formula)`).
fn look(
    ctx: &Context,
    nb: &Notebook,
    assets: &NotebookAssets,
    page: usize,
    rect: [f32; 4],
    language: &str,
    read: Option<bool>,
) -> mpsc::Receiver<Said> {
    let (tx, rx) = mpsc::channel();
    use crate::model::document as paper;
    let mut one = Notebook::new(
        "",
        None,
        paper::CoverStyle::NoCover,
        paper::PaperSize::A4,
        paper::PaperTemplate::Blank,
        paper::PaperTheme::White,
    );
    one.id = nb.id;
    one.pages = vec![nb.pages[page].clone()];
    let (assets, language, ctx) = (assets.clone(), language.to_owned(), ctx.clone());
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let cut = cut_out(&one, &assets, rect);
        let text = read.map(|math| {
            let picture = cut.as_ref().map_err(Clone::clone)?;
            let png = png(picture)?;
            crate::ocr::recognize_selection_crop(&png, &language, math)
        });
        if let Ok(picture) = cut {
            let _ = tx.send(Said::Picture(picture));
        }
        if let Some(text) = text {
            let _ = tx.send(Said::Text(text));
        }
        ctx.request_repaint();
    });
    rx
}

fn cut_out(
    nb: &Notebook,
    assets: &NotebookAssets,
    rect: [f32; 4],
) -> Result<image::RgbImage, String> {
    let (page_w, page_h) = nb.pages[0].effective_dimensions_mm();
    let wide = (page_w / (rect[2] - rect[0]).max(1.0) * WIDTH_PX).clamp(1800.0, 4096.0);
    let all =
        crate::engine::pdf_io::render_page_rgb(nb, assets, 0, wide as u32, Default::default())?;
    let (sx, sy) = (all.width() as f32 / page_w, all.height() as f32 / page_h);
    let (x, y) = ((rect[0] * sx) as u32, (rect[1] * sy) as u32);
    let w =
        (((rect[2] - rect[0]) * sx).ceil() as u32).clamp(1, all.width().saturating_sub(x).max(1));
    let h =
        (((rect[3] - rect[1]) * sy).ceil() as u32).clamp(1, all.height().saturating_sub(y).max(1));
    Ok(image::imageops::crop_imm(&all, x, y, w, h).to_image())
}

fn png(picture: &image::RgbImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Paints the box on its page. While it is read, a light goes over it.
pub(super) fn paint(
    painter: &egui::Painter,
    app: &NoteSysApp,
    page: &Page,
    to_screen: impl Fn(f32, f32) -> Pos2,
) {
    let Some(s) = &app.text_select.snip else {
        return;
    };
    if s.page_id != page.id {
        return;
    }
    let r = Rect::from_two_pos(
        to_screen(s.rect[0], s.rect[1]),
        to_screen(s.rect[2], s.rect[3]),
    );
    s.on_screen.set(Some(r));
    let accent = accent_color();
    let shown = motion::enter_progress(painter.ctx(), Id::unique(("snip_box", rect_key(s.rect))));
    // The rest of the page steps back.
    let dim = Color32::from_black_alpha((24.0 * shown.min(1.0)) as u8);
    let clip = painter.clip_rect();
    for side in [
        Rect::from_min_max(clip.min, egui::pos2(clip.right(), r.top())),
        Rect::from_min_max(egui::pos2(clip.left(), r.bottom()), clip.max),
        Rect::from_min_max(egui::pos2(clip.left(), r.top()), r.left_bottom()),
        Rect::from_min_max(r.right_top(), egui::pos2(clip.right(), r.bottom())),
    ] {
        if side.is_positive() {
            painter.rect_filled(side, 0.0, dim);
        }
    }
    let edge = egui::Stroke::new(1.5, accent);
    painter.rect_stroke(r, 4.0, edge, egui::StrokeKind::Outside);
    if s.reading && !motion::reduced(painter.ctx()) {
        let t = painter.ctx().input(|i| i.time) as f32;
        motion::light_sweep_band(
            painter,
            r,
            4.0,
            (t * 0.7).fract(),
            accent.gamma_multiply(0.35),
        );
        painter.ctx().request_repaint();
    }
}

fn rect_key(r: [f32; 4]) -> [u32; 4] {
    r.map(f32::to_bits)
}

/// The panel beside the box.
pub(super) fn show(ctx: &Context, app: &mut NoteSysApp) {
    let Some(mut s) = app.text_select.snip.take() else {
        return;
    };
    let here = app
        .open_docs
        .get(app.active_tab)
        .is_some_and(|d| d.notebook.id == s.notebook);
    if !here {
        return;
    }
    while let Ok(said) = s.said.try_recv() {
        match said {
            Said::Picture(p) => s.picture = Some(p),
            Said::Text(read) => {
                s.reading = false;
                match read {
                    Ok(text) => s.text = text,
                    Err(why) => s.note = crate::i18n::heard(&why).into_owned(),
                }
            }
        }
    }
    if s.translate && !s.reading {
        s.translate = false;
        if !s.text.trim().is_empty() {
            app.open_translate(Some(s.text));
            return;
        }
        if s.note.is_empty() {
            s.note = crate::i18n::say("There is no text in this box").to_owned();
        }
    }
    let Some(on_page) = s.on_screen.get() else {
        app.text_select.snip = Some(s);
        return;
    };

    let screen = ctx.content_rect().shrink(12.0);
    let wide = 340.0;
    // Beside the box, on the side with more room; below it when the box is wide.
    let at = if screen.right() - on_page.right() > wide + 24.0 {
        egui::pos2(on_page.right() + 14.0, on_page.top())
    } else if on_page.left() - screen.left() > wide + 24.0 {
        egui::pos2(on_page.left() - wide - 14.0, on_page.top())
    } else {
        let tall = ctx
            .memory(|m| m.area_rect(Id::unique("snip_panel")))
            .map_or(240.0, |r| r.height());
        let left = on_page.center().x - wide * 0.5;
        if on_page.bottom() + 14.0 + tall < screen.bottom() {
            egui::pos2(left, on_page.bottom() + 14.0)
        } else {
            egui::pos2(left, on_page.top() - 14.0 - tall)
        }
    };
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut again = false;
    let mut act = None;
    let area = egui::Area::new(Id::unique("snip_panel"))
        .fixed_pos(at)
        .constrain_to(screen)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            surfaces::frame(
                ui,
                18,
                surfaces::Elevation::Popover,
                Margin::same(12),
                |ui| {
                    ui.set_width(wide - 24.0);
                    ui.horizontal(|ui| {
                        again = widgets::segmented(
                            ui,
                            &mut s.math,
                            &[
                                (false, crate::i18n::say("Text")),
                                (true, crate::i18n::say("Math")),
                            ],
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close |= dark_icon_button(
                                ui,
                                IconKind::Close,
                                false,
                                crate::i18n::say("Close"),
                                26.0,
                            )
                            .clicked();
                        });
                    });
                    ui.add_space(8.0);
                    if s.reading {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0).color(accent_ink()));
                            ui.label(
                                RichText::new(if s.translate {
                                    crate::i18n::say("Reading, then translating…")
                                } else {
                                    crate::i18n::say("Reading…")
                                })
                                .size(12.5)
                                .color(text_muted()),
                            );
                        });
                    } else if s.text.is_empty() {
                        ui.label(RichText::new(&s.note).size(12.5).color(text_muted()));
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(180.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut s.text)
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    }
                    ui.add_space(10.0);
                    let words = !s.reading && !s.text.is_empty();
                    let picture = s.picture.is_some();
                    let rows = [
                        [
                            (
                                IconKind::Copy,
                                crate::i18n::say("Copy text"),
                                words,
                                Act::CopyText,
                            ),
                            (
                                IconKind::Image,
                                crate::i18n::say("Copy picture"),
                                picture,
                                Act::CopyPicture,
                            ),
                        ],
                        [
                            (
                                IconKind::TextBox,
                                crate::i18n::say("To text box"),
                                words,
                                Act::Box,
                            ),
                            (
                                IconKind::AddPage,
                                crate::i18n::say("Put on page"),
                                picture,
                                Act::Place,
                            ),
                        ],
                        [
                            (
                                IconKind::Flashcards,
                                crate::i18n::say("Flash card"),
                                picture,
                                Act::Card,
                            ),
                            (IconKind::Translate, "Translate", words, Act::Translate),
                        ],
                        [
                            (IconKind::Check, crate::i18n::say("Task"), words, Act::Task),
                            (
                                IconKind::Page,
                                crate::i18n::say("To Knowledge"),
                                picture,
                                Act::Knowledge,
                            ),
                        ],
                    ];
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for row in rows {
                        ui.columns(2, |sides| {
                            for (ui, (icon, label, on, what)) in sides.iter_mut().zip(row) {
                                ui.add_enabled_ui(on, |ui| {
                                    let main = matches!(what, Act::CopyText);
                                    if widgets::full_width_button(
                                        ui,
                                        Some(icon),
                                        label,
                                        main,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        act = Some(what);
                                    }
                                });
                            }
                        });
                    }
                },
            );
        });
    motion::pop_layer(
        ctx,
        area.response.layer_id,
        Id::unique(("snip_panel_pop", rect_key(s.rect))),
        on_page.center(),
        0.9,
    );
    if let Some(act) = act {
        close |= run(ctx, app, &s, act);
    }
    if close {
        return;
    }
    let (page, rect) = (s.page, s.rect);
    app.text_select.snip = Some(s);
    if again {
        start(ctx, app, app.active_tab, page, rect);
    }
}

#[derive(Clone, Copy)]
enum Act {
    CopyText,
    CopyPicture,
    Box,
    Place,
    Card,
    Translate,
    Task,
    Knowledge,
}

/// A task with the words of the snip. A date in them is the day it is due.
fn task_from(text: &str, today: chrono::NaiveDate) -> (KnowledgeTask, String) {
    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let due = crate::engine::study::find_date(&title, today);
    let said = due.map_or_else(
        || crate::i18n::say("Task added").to_owned(),
        |d| crate::i18n::fill("Task added for {}", &[&(d.said("%-d %B"))]),
    );
    let task = KnowledgeTask {
        title: title.chars().take(200).collect(),
        due_date: due.map(|d| d.format("%Y-%m-%d").to_string()),
        ..Default::default()
    };
    (task, said)
}

/// Puts the snip on the Knowledge page "Snips", with a link back to where it is from.
fn keep(space: &mut KnowledgeSpace, s: &Snip, from: &str, picture: String) {
    const PAGE: &str = "Snips";
    let there = |n: &KnowledgeNote| n.title == PAGE && !n.trashed && !n.locked;
    let at = space
        .notes
        .iter()
        .position(|n| there(n))
        .unwrap_or_else(|| {
            let note = KnowledgeNote {
                title: PAGE.to_owned(),
                ..Default::default()
            };
            space.notes.insert(0, note.into());
            0
        });
    let note = &mut space.notes[at];
    let link = crate::engine::win_shell::build_page_uri(s.notebook, s.page + 1);
    let from = from.replace(['[', ']'], "");
    let source = format!("[{from}, page {}]({link})", s.page + 1);
    note.blocks.push(NotionBlock {
        details: picture,
        ..NotionBlock::new(NotionBlockKind::Image, "")
    });
    if !s.text.trim().is_empty() {
        let text = s.text.trim();
        note.blocks
            .push(NotionBlock::new(NotionBlockKind::Paragraph, text));
    }
    note.blocks
        .push(NotionBlock::new(NotionBlockKind::Paragraph, source));
    note.sync_body_from_blocks();
    note.updated_at = chrono::Utc::now();
    space.dirty = true;
}

/// Does it. True when the snip has served its purpose.
fn run(ctx: &Context, app: &mut NoteSysApp, s: &Snip, act: Act) -> bool {
    match act {
        Act::CopyText => {
            ctx.copy_text(s.text.clone());
            app.notify("Text copied");
            return false;
        }
        Act::CopyPicture => {
            if let Some(p) = &s.picture {
                let size = [p.width() as usize, p.height() as usize];
                ctx.copy_image(ColorImage::from_rgb(size, p.as_raw()));
                app.notify("Picture copied");
            }
            return false;
        }
        Act::Translate => {
            app.open_translate(Some(s.text.clone()));
            return true;
        }
        Act::Card => {
            let Some(bytes) = s.picture.as_ref().and_then(|p| png(p).ok()) else {
                return false;
            };
            match crate::engine::knowledge_blocks::store_bytes("snip.png", &bytes) {
                Ok(name) => {
                    let mut card = crate::model::library::Flashcard::new("", s.text.trim());
                    card.image = Some(name);
                    card.source_notebook_id = Some(s.notebook);
                    card.source_page = Some(s.page);
                    app.library
                        .set_named(crate::i18n::say("Snips"))
                        .cards
                        .push(card);
                    app.persist_library();
                    app.notify("Card added to Snips");
                }
                Err(e) => app.notify(crate::i18n::fill("Could not keep the picture: {e}", &[&e])),
            }
            return true;
        }
        Act::Task => {
            let today = chrono::Local::now().date_naive();
            let (task, said) = task_from(&s.text, today);
            app.knowledge_space.tasks.insert(0, task);
            app.knowledge_space.dirty = true;
            app.notify(said);
            return true;
        }
        Act::Knowledge => {
            let Some(bytes) = s.picture.as_ref().and_then(|p| png(p).ok()) else {
                return false;
            };
            let from = app.library.notebooks.iter().find(|n| n.id == s.notebook);
            let from = from.map_or_else(
                || crate::i18n::say("Notebook").to_owned(),
                |n| n.title.clone(),
            );
            match crate::engine::knowledge_blocks::store_bytes("snip.png", &bytes) {
                Ok(name) => {
                    keep(&mut app.knowledge_space, s, &from, name);
                    app.notify("Added to Snips in Knowledge");
                }
                Err(e) => app.notify(crate::i18n::fill("Could not keep the picture: {e}", &[&e])),
            }
            return true;
        }
        Act::Box | Act::Place => {}
    }
    let tab = app.active_tab;
    let Some(doc) = app.open_docs.get_mut(tab) else {
        return true;
    };
    let Some((page_w, page_h)) = doc
        .notebook
        .pages
        .get(s.page)
        .map(Page::effective_dimensions_mm)
    else {
        return true;
    };
    let (w, h) = (s.rect[2] - s.rect[0], s.rect[3] - s.rect[1]);
    // Next to the original where there is room, so that both can be seen.
    let x = (s.rect[0] + 6.0).min((page_w - w).max(0.0));
    let y = if s.rect[3] + 4.0 + h < page_h {
        s.rect[3] + 4.0
    } else {
        (s.rect[1] - h - 4.0).max(0.0)
    };
    if matches!(act, Act::Box) {
        doc.push_undo_snapshot(s.page);
        let id = Uuid::new_v4();
        doc.notebook.pages[s.page].text_boxes.push(TextBox {
            id,
            x,
            y,
            width: w.max(40.0),
            height: h.max(12.0),
            text: s.text.trim().to_owned(),
            ..Default::default()
        });
        doc.active_text_box_id = Some(id);
        app.tools.active_tool = crate::ui::state::ActiveTool::TextBox;
    } else {
        let Some(bytes) = s.picture.as_ref().and_then(|p| png(p).ok()) else {
            return false;
        };
        doc.push_undo_snapshot(s.page);
        let name = format!("snip_{}.png", Uuid::new_v4());
        doc.assets.files.insert(name.clone(), bytes);
        doc.notebook.pages[s.page].images.push(PageImage {
            id: Uuid::new_v4(),
            asset_name: name,
            x,
            y,
            width: w,
            height: h,
            ..Default::default()
        });
    }
    if let Some(doc) = app.open_docs.get_mut(tab) {
        doc.notebook.pages[s.page].bump_dirty();
        doc.notebook.touch();
        doc.dirty = true;
        doc.invalidate_quadtree(s.page);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, x: f32, y: f32) -> crate::model::document::PdfTextSpan {
        crate::model::document::PdfTextSpan {
            text: text.to_owned(),
            x_mm: x,
            y_mm: y,
            height_mm: 4.0,
            width_mm: text.len() as f32 * 2.0,
            offsets_mm: (0..=text.len()).map(|i| i as f32 * 2.0).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn symbols_go_back_into_their_sentence_and_columns_stay_apart() {
        let mut page = Page::default();
        page.pdf_text_spans = vec![
            span("heat   from", 10.0, 10.0),
            span("second line", 10.0, 16.0),
            span("Q", 20.0, 10.5),
            span("other column", 80.0, 10.0),
        ]
        .into();
        let (lines, quads) = printed_text(&page, [0.0, 0.0, 200.0, 100.0]);
        assert_eq!(lines, ["heat Q from", "second line", "other column"]);
        assert_eq!(quads.len(), 4);
        // Only what is really inside.
        let (lines, _) = printed_text(&page, [0.0, 0.0, 18.0, 13.0]);
        assert_eq!(lines, ["heat"]);
        assert!(is_formula("= = 1-\nQh\nW\nQh\nQc"));
        assert!(!is_formula(
            "A heat engine takes heat\nfrom a\nhot reservoir"
        ));
    }

    #[test]
    fn a_kept_snip_is_in_the_text_that_search_reads() {
        let snip = |text: &str| Snip {
            text: text.to_owned(),
            notebook: Uuid::nil(),
            page: 0,
            page_id: Uuid::nil(),
            rect: [0.0; 4],
            on_screen: Cell::new(None),
            picture: None,
            math: false,
            reading: false,
            note: String::new(),
            translate: false,
            said: mpsc::channel().1,
        };
        let mut space = KnowledgeSpace::default();
        keep(&mut space, &snip("heat engine"), "Physics", String::new());
        keep(&mut space, &snip("entropy"), "Physics", String::new());
        let note = space.notes.iter().find(|n| n.title == "Snips").unwrap();
        assert!(note.body.contains("heat engine") && note.body.contains("entropy"));
    }

    #[test]
    fn a_snip_becomes_a_task_with_its_date() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let (task, _) = task_from("Hand in problem\nsheet 7 by 2027-01-15", today);
        assert_eq!(task.title, "Hand in problem sheet 7 by 2027-01-15");
        assert_eq!(task.due_date.as_deref(), Some("2027-01-15"));
        let (task, said) = task_from("Read chapter 3", today);
        assert_eq!((task.due_date, said.as_str()), (None, "Task added"));
    }

    #[test]
    fn boxes_touch_only_where_they_meet() {
        let a = [10.0, 10.0, 20.0, 20.0];
        assert!(touch(a, [15.0, 15.0, 30.0, 30.0]));
        assert!(!touch(a, [21.0, 10.0, 30.0, 20.0]));
        assert!(!touch(a, [10.0, 21.0, 20.0, 30.0]));
    }
}
