//! Dragging blocks around a Knowledge page, and its image and file blocks.

use crate::ui::spoken::Tip as _;
use std::sync::{Arc, Mutex};

use egui::{
    Align, Color32, ColorImage, CornerRadius, Id, Layout, Rect, RichText, Sense, Stroke,
    TextureHandle, Ui, pos2, vec2,
};
use uuid::Uuid;

use super::icons::IconKind;
use super::knowledge_panes as panes;
use super::knowledge_standalone::soft_button;
use super::nsm::{self, ButtonVariant};
use super::theme::*;
use crate::engine::knowledge_blocks as tree;
use crate::engine::knowledge_query::{Hit, Query};
use crate::engine::knowledge_standalone::{KnowledgeSpace, NotionBlock, NotionBlockKind};
use crate::engine::knowledge_vault::{link_heading, link_page};

pub const INDENT_W: f32 = 24.0;

/// A block being dragged, and where the pointer took hold of it.
#[derive(Clone, Copy, PartialEq)]
pub struct BlockDrag {
    pub block: Uuid,
    pub peek: bool,
    grab_x: f32,
}

pub fn dragged(ctx: &egui::Context) -> Option<BlockDrag> {
    egui::DragAndDrop::payload::<BlockDrag>(ctx).map(|d| *d)
}

/// Lets the block's handle start a drag as well as open its menu.
pub fn drag_handle(ui: &Ui, handle: &egui::Response, block: Uuid, peek: bool) {
    let id = Id::unique(("kb_drag", block, peek));
    let resp = ui.interact(handle.rect, id, Sense::drag());
    if resp.drag_started()
        && let Some(p) = resp.interact_pointer_pos()
    {
        egui::DragAndDrop::set_payload(
            ui.ctx(),
            BlockDrag {
                block,
                peek,
                grab_x: p.x,
            },
        );
    }
}

/// Shows where the dragged block will land and moves it on release. `rows` holds each visible
/// block's index and rectangle, top to bottom.
pub fn drop_blocks(
    ui: &mut Ui,
    blocks: &mut Vec<NotionBlock>,
    rows: &[(usize, Rect)],
    left: f32,
    width: f32,
    peek: bool,
) -> bool {
    let Some(drag) = dragged(ui.ctx()).filter(|d| d.peek == peek) else {
        return false;
    };
    let (Some(from), Some(p)) = (
        blocks.iter().position(|b| b.id == drag.block),
        ui.ctx().pointer_interact_pos(),
    ) else {
        return false;
    };
    let clip = ui.clip_rect();
    let edge = 48.0;
    if p.y < clip.top() + edge {
        ui.scroll_with_delta(vec2(0.0, 10.0));
        ui.ctx().request_repaint();
    } else if p.y > clip.bottom() - edge {
        ui.scroll_with_delta(vec2(0.0, -10.0));
        ui.ctx().request_repaint();
    }
    let below = rows.iter().find(|(_, r)| p.y < r.center().y);
    let to = below.map_or(blocks.len(), |(i, _)| *i);
    let (min, max) = tree::drop_range(blocks, from, to);
    // Sideways movement picks the level.
    let steps = ((p.x - drag.grab_x) / INDENT_W).round();
    let wanted = (f32::from(blocks[from].indent) + steps).clamp(0.0, 32.0) as u8;
    let indent = wanted.clamp(min, max);
    let y = match below {
        Some((_, r)) => r.top() - 2.0,
        None => rows.last().map_or(clip.top(), |(_, r)| r.bottom() + 2.0),
    };
    let x = left + f32::from(indent) * INDENT_W;
    ui.painter().rect_filled(
        Rect::from_min_max(pos2(x, y - 1.5), pos2(left + width, y + 1.5)),
        CornerRadius::same(2),
        accent_color(),
    );
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    ui.input(|i| i.pointer.any_released()) && tree::move_to(blocks, from, to, indent)
}

// -------------------------------------------------------------------------------------- images

#[derive(Clone)]
enum Picture {
    Loading,
    Ready(TextureHandle),
    Failed,
}

type Slot = Arc<Mutex<Picture>>;

fn decode(path: &std::path::Path) -> Option<ColorImage> {
    let mut img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    if img.width().max(img.height()) > 1920 {
        img = img.thumbnail(1920, 1920);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// The picture of a stored file, decoded once on its own thread.
fn picture(ctx: &egui::Context, name: &str) -> Picture {
    let id = Id::unique(("kb_picture", name));
    if let Some(slot) = ctx.data(|d| d.get_temp::<Slot>(id)) {
        return slot.lock().map_or(Picture::Failed, |p| p.clone());
    }
    let Some(path) = tree::stored_file(name) else {
        return Picture::Failed;
    };
    let slot: Slot = Arc::new(Mutex::new(Picture::Loading));
    ctx.data_mut(|d| d.insert_temp(id, slot.clone()));
    let (ctx, name) = (ctx.clone(), name.to_owned());
    std::thread::spawn(move || {
        let done = decode(&path)
            .and_then(|img| {
                crate::engine::pdf_view::safe_load_texture(
                    &ctx,
                    name,
                    img,
                    egui::TextureOptions::LINEAR,
                )
            })
            .map_or(Picture::Failed, Picture::Ready);
        if let Ok(mut p) = slot.lock() {
            *p = done;
        }
        ctx.request_repaint();
    });
    Picture::Loading
}

/// The picture of a stored file, once it has been read.
pub fn texture(ctx: &egui::Context, name: &str) -> Option<TextureHandle> {
    match picture(ctx, name) {
        Picture::Ready(t) => Some(t),
        _ => None,
    }
}

fn error_id(block: Uuid) -> Id {
    Id::unique(("kb_error", block))
}

/// Asks for a file and copies it into the block.
fn choose(ui: &Ui, blk: &mut NotionBlock) -> bool {
    let mut dialog = rfd::FileDialog::new();
    if blk.kind == NotionBlockKind::Image {
        dialog = dialog.add_filter(crate::i18n::say("Images"), &tree::IMAGE_TYPES);
    }
    let Some(path) = dialog.pick_file() else {
        return false;
    };
    match tree::store_file(&path) {
        Ok(name) => {
            blk.details = name;
            if blk.kind == NotionBlockKind::File {
                blk.text = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
            }
            ui.data_mut(|d| d.remove::<String>(error_id(blk.id)));
            true
        }
        Err(e) => {
            let text = crate::i18n::fill("Could not add the file: {e}", &[&e]);
            ui.data_mut(|d| d.insert_temp(error_id(blk.id), text));
            false
        }
    }
}

fn empty_block(ui: &mut Ui, blk: &mut NotionBlock, locked: bool) -> bool {
    let mut changed = false;
    let (icon, label) = if blk.kind == NotionBlockKind::Image {
        (IconKind::Image, crate::i18n::say("Choose an image"))
    } else {
        (IconKind::Folder, crate::i18n::say("Choose a file"))
    };
    ui.add_enabled_ui(!locked, |ui| {
        let id = ("kb_choose", blk.id);
        if nsm::button(ui, id, Some(icon), label, ButtonVariant::Secondary, 36.0).clicked() {
            changed = choose(ui, blk);
        }
    });
    if let Some(e) = ui.data(|d| d.get_temp::<String>(error_id(blk.id))) {
        ui.label(RichText::new(e).size(12.0).color(status_danger()));
    }
    changed
}

/// Draws an Image block. Returns true when it changed.
pub fn image_block(ui: &mut Ui, blk: &mut NotionBlock, width: f32, locked: bool) -> bool {
    if blk.details.is_empty() {
        return empty_block(ui, blk, locked);
    }
    let mut changed = false;
    let shown = if blk.width_pct == 0 {
        100
    } else {
        blk.width_pct.clamp(20, 100)
    };
    let w = width * f32::from(shown) / 100.0;
    match picture(ui.ctx(), &blk.details) {
        Picture::Loading => {
            let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.6), Sense::hover());
            ui.painter()
                .rect_filled(r, CornerRadius::same(8), fill_soft());
        }
        Picture::Failed => {
            ui.label(
                RichText::new(crate::i18n::say("This image is missing or cannot be read."))
                    .size(12.5)
                    .color(text_muted()),
            );
            changed |= empty_block(ui, blk, locked);
        }
        Picture::Ready(tex) => {
            let size = tex.resolution_vec2();
            // Small pictures are not blown up unless a width was chosen.
            let w = if blk.width_pct == 0 { w.min(size.x) } else { w };
            let (r, resp) = ui.allocate_exact_size(vec2(w, w * size.y / size.x), Sense::click());
            egui::Image::new(&tex)
                .corner_radius(CornerRadius::same(8))
                .paint_at(ui, r);
            if !locked {
                changed |= resize_grip(ui, blk, r, width);
            }
            if resp.double_clicked() && !locked && super::drawing::is_drawing(&blk.details) {
                super::drawing::open(ui.ctx(), blk.id, &blk.details);
            } else if resp.double_clicked()
                && let Some(path) = tree::stored_file(&blk.details)
            {
                super::quicklook_view::open_path(ui.ctx(), path);
            }
            resp.context_menu(|ui| {
                ui.add_enabled_ui(!locked, |ui| {
                    if super::drawing::is_drawing(&blk.details)
                        && ui.button(crate::i18n::say("Edit drawing")).clicked()
                    {
                        super::drawing::open(ui.ctx(), blk.id, &blk.details);
                        ui.close();
                    }
                    if ui.button(crate::i18n::say("Replace image")).clicked() {
                        changed |= choose(ui, blk);
                        ui.close();
                    }
                    if ui.button(crate::i18n::say("Fit to page")).clicked() {
                        blk.width_pct = 100;
                        changed = true;
                        ui.close();
                    }
                });
            });
        }
    }
    if !locked || !blk.text.is_empty() {
        ui.add_enabled_ui(!locked, |ui| {
            changed |= ui
                .add(
                    line_edit(&mut blk.text)
                        .font(egui::FontId::proportional(12.0))
                        .text_color(text_secondary())
                        .frame(egui::Frame::NONE)
                        .hint_text(crate::i18n::say("Add a caption…"))
                        .desired_width(width),
                )
                .changed();
        });
    }
    changed
}

/// The bar at an image's right edge that sets its width.
fn resize_grip(ui: &Ui, blk: &mut NotionBlock, image: Rect, width: f32) -> bool {
    let bar = Rect::from_center_size(
        pos2(image.right() - 8.0, image.center().y),
        vec2(4.0, 40.0_f32.min(image.height() * 0.6)),
    );
    let id = Id::unique(("kb_grip", blk.id));
    let resp = ui
        .interact(bar.expand(6.0), id, Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if resp.hovered() || resp.dragged() || ui.rect_contains_pointer(image) {
        ui.painter().rect(
            bar,
            CornerRadius::same(2),
            Color32::WHITE,
            Stroke::new(1.0_f32, Color32::from_black_alpha(120)),
            egui::StrokeKind::Outside,
        );
    }
    if resp.dragged()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let share = (p.x + 8.0 - image.left()) / width.max(1.0) * 100.0;
        let next = share.round().clamp(20.0, 100.0) as u8;
        if next != blk.width_pct {
            blk.width_pct = next;
            return true;
        }
    }
    false
}

/// Draws a File block. Returns true when it changed.
pub fn file_block(ui: &mut Ui, blk: &mut NotionBlock, width: f32, locked: bool) -> bool {
    if blk.details.is_empty() {
        return empty_block(ui, blk, locked);
    }
    let mut changed = false;
    nsm::card(ui, None, None, |ui| {
        ui.set_width((width - 26.0).max(140.0));
        ui.horizontal(|ui| {
            let kind = blk.details.rsplit('.').next().unwrap_or("").to_uppercase();
            ui.label(RichText::new(kind).size(11.0).color(text_muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if soft_button(ui, crate::i18n::say("Open")).clicked()
                    && let Some(path) = tree::stored_file(&blk.details)
                {
                    super::quicklook_view::open_path(ui.ctx(), path);
                }
                if soft_button(ui, crate::i18n::say("Save a copy")).clicked()
                    && let Some(path) = tree::stored_file(&blk.details)
                    && let Some(to) = rfd::FileDialog::new().set_file_name(&blk.text).save_file()
                    && let Err(e) = std::fs::copy(path, to)
                {
                    let text = crate::i18n::fill("Could not save the copy: {e}", &[&e]);
                    ui.data_mut(|d| d.insert_temp(error_id(blk.id), text));
                }
                ui.add_enabled_ui(!locked, |ui| {
                    changed |= ui
                        .add(
                            line_edit(&mut blk.text)
                                .frame(egui::Frame::NONE)
                                .hint_text(crate::i18n::say("File name"))
                                .desired_width(ui.available_width()),
                        )
                        .changed();
                });
            });
        });
        if let Some(e) = ui.data(|d| d.get_temp::<String>(error_id(blk.id))) {
            ui.label(RichText::new(e).size(12.0).color(status_danger()));
        }
    });
    changed
}

/// A stored picture or file, for reading only.
pub fn attachment(ui: &mut Ui, blk: &NotionBlock, width: f32) {
    if blk.kind == NotionBlockKind::Image
        && let Picture::Ready(tex) = picture(ui.ctx(), &blk.details)
    {
        let size = tex.resolution_vec2();
        let w = width.min(size.x);
        let (r, _) = ui.allocate_exact_size(vec2(w, w * size.y / size.x), Sense::hover());
        egui::Image::new(&tex)
            .corner_radius(CornerRadius::same(8))
            .paint_at(ui, r);
        return;
    }
    let name = if blk.text.trim().is_empty() {
        crate::i18n::say(blk.kind.label())
    } else {
        blk.text.trim()
    };
    ui.label(
        RichText::new(format!("⊟  {name}"))
            .size(13.0)
            .color(text_secondary()),
    );
}

// ------------------------------------------------------------------- embedded pages and searches

/// What the reader did in an embedded page or a live search.
pub enum LiveAct {
    Open(Uuid, Option<Uuid>),
    /// Tick or untick a to-do on another page.
    Toggle(Uuid, Uuid),
}

fn live_frame(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui, f32)) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            let w = (width - 24.0).max(160.0);
            ui.set_width(w);
            add(ui, w);
        });
}

/// The part of a page an embed shows: all of it, or one heading with what is below it.
fn section<'a>(blocks: &'a [NotionBlock], heading: Option<&str>) -> &'a [NotionBlock] {
    let level = |b: &NotionBlock| match b.kind {
        NotionBlockKind::Heading1 => 1,
        NotionBlockKind::Heading2 | NotionBlockKind::ToggleHeading => 2,
        NotionBlockKind::Heading3 => 3,
        _ => 9,
    };
    let Some(heading) = heading else {
        return blocks;
    };
    let Some(from) = blocks
        .iter()
        .position(|b| level(b) < 9 && b.text.trim().eq_ignore_ascii_case(heading))
    else {
        return blocks;
    };
    let end = blocks[from + 1..]
        .iter()
        .position(|b| level(b) <= level(&blocks[from]))
        .map_or(blocks.len(), |n| from + 1 + n);
    &blocks[from..end]
}

/// Another page shown in place. `at` is the page and block the embed is on.
pub fn embed_block(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    at: (usize, usize),
    width: f32,
    locked: bool,
    nav: &mut panes::InlineNav,
) -> (bool, Option<LiveAct>) {
    let (mut changed, mut act) = (false, None);
    let own = ks.notes[at.0].id;
    let target = ks.notes[at.0].blocks[at.1].text.clone();
    let index = panes::link_index(&ks.notes);
    let id = index
        .titles
        .get(&link_page(&target).to_lowercase())
        .copied();
    let field = Id::unique(("kb_embed", ks.notes[at.0].blocks[at.1].id));
    let editing = ui.memory(|m| m.has_focus(field));
    let page = id
        .filter(|id| *id != own && !editing)
        .and_then(|id| ks.notes.iter().find(|n| n.id == id));
    let Some(page) = page else {
        live_frame(ui, width, |ui, w| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("⊡").size(15.0).color(text_muted()));
                let text = &mut ks.notes[at.0].blocks[at.1].text;
                let resp = ui.add_enabled(
                    !locked,
                    line_edit(text)
                        .id(field)
                        .frame(egui::Frame::NONE)
                        .hint_text(crate::i18n::say("Page to show here"))
                        .desired_width(w - 32.0),
                );
                changed |= resp.changed();
                if editing && !target.trim().is_empty() {
                    let low = target.trim().to_lowercase();
                    let mut hits: Vec<&str> = ks
                        .notes
                        .iter()
                        .filter(|n| !n.trashed && n.id != own)
                        .map(|n| n.title.trim())
                        .filter(|t| t.to_lowercase().contains(&low) && *t != target.trim())
                        .collect();
                    hits.sort_by_key(|t| t.len());
                    hits.truncate(6);
                    let mut picked = None;
                    if !hits.is_empty() {
                        egui::Area::new(field.with("menu"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(resp.rect.left_bottom() + vec2(0.0, 8.0))
                            .show(ui.ctx(), |ui| {
                                super::surfaces::frame(
                                    ui,
                                    12,
                                    super::surfaces::Elevation::Popover,
                                    egui::Margin::same(8),
                                    |ui| {
                                        ui.set_width(272.0);
                                        for t in &hits {
                                            if panes::row(ui, "◇", t, false, 0.0).clicked() {
                                                picked = Some((*t).to_owned());
                                            }
                                        }
                                    },
                                );
                            });
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && id.is_none() {
                        picked = picked.or_else(|| hits.first().map(|t| (*t).to_owned()));
                    }
                    if let Some(t) = picked {
                        ks.notes[at.0].blocks[at.1].text = t;
                        changed = true;
                        ui.memory_mut(|m| m.surrender_focus(field));
                    }
                }
            });
            if id == Some(own) {
                ui.label(
                    RichText::new(crate::i18n::say("A page cannot show itself."))
                        .size(12.0)
                        .color(text_muted()),
                );
            } else if !editing && !target.trim().is_empty() {
                ui.label(
                    RichText::new(crate::i18n::say("There is no page with this name yet."))
                        .size(12.0)
                        .color(text_muted()),
                );
            }
        });
        return (changed, act);
    };
    live_frame(ui, width, |ui, w| {
        let title = format!("{}  {}", page.icon, page.title);
        let head = ui.add(
            egui::Label::new(
                RichText::new(title)
                    .size(13.0)
                    .family(semibold_family())
                    .color(text_secondary()),
            )
            .selectable(false)
            .sense(Sense::click()),
        );
        if head
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .tip("Open this page")
            .clicked()
        {
            act = Some(LiveAct::Open(page.id, None));
        }
        ui.add_space(4.0);
        let shown = section(&page.blocks, link_heading(&target));
        egui::ScrollArea::vertical()
            .id_salt(("kb_embed_scroll", field))
            .max_height(420.0)
            .min_scrolled_height(420.0)
            .show(ui, |ui| panes::read_blocks(ui, shown, w - 12.0, nav));
    });
    (changed, act)
}

type Found = Arc<(u64, String, Vec<Hit>)>;

/// A search whose results stay up to date.
pub fn query_block(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    at: (usize, usize),
    width: f32,
    locked: bool,
    want_focus: bool,
) -> (bool, Option<LiveAct>) {
    let (mut changed, mut act) = (false, None);
    let own = ks.notes[at.0].id;
    let block = ks.notes[at.0].blocks[at.1].id;
    let text = ks.notes[at.0].blocks[at.1].text.clone();
    let key = Id::unique(("kb_query", block));
    let seen = panes::pages_signature(&ks.notes);
    let found = ui
        .data(|d| d.get_temp::<Found>(key))
        .filter(|f| f.0 == seen && f.1 == text)
        .unwrap_or_else(|| {
            let hits = Query::parse(&text).run(ks, Some(own));
            let f: Found = Arc::new((seen, text.clone(), hits));
            ui.data_mut(|d| d.insert_temp(key, Arc::clone(&f)));
            f
        });
    let hits = &found.2;
    live_frame(ui, width, |ui, w| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 24.0), Sense::hover());
            super::icons::paint_icon(
                ui.painter(),
                Rect::from_center_size(r.center(), vec2(15.0, 15.0)),
                IconKind::Search,
                text_muted(),
            );
            let resp = ui.add_enabled(
                !locked,
                line_edit(&mut ks.notes[at.0].blocks[at.1].text)
                    .font(egui::FontId::new(13.0, mono_family()))
                    .frame(egui::Frame::NONE)
                    .hint_text(crate::i18n::say("tag:biology task:open sort:title"))
                    .desired_width(w - 72.0),
            );
            if want_focus {
                resp.request_focus();
            }
            changed |= resp.changed();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(hits.len().to_string())
                        .size(12.0)
                        .color(text_muted()),
                );
            });
        });
        if text.trim().is_empty() {
            ui.label(
                RichText::new(
                    crate::i18n::say("Words, tag:, in:, status: or any property, task:open, sort:, limit:. A minus in front leaves things out."),
                )
                .size(12.0)
                .color(text_muted()),
            );
            return;
        }
        if hits.is_empty() {
            ui.label(
                RichText::new(crate::i18n::say("Nothing matches yet."))
                    .size(12.5)
                    .color(text_muted()),
            );
            return;
        }
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt(("kb_query_scroll", block))
            .max_height(336.0)
            .min_scrolled_height(336.0)
            .show(ui, |ui| {
                for h in hits {
                    let page = ks.notes.iter().find(|n| n.id == h.page);
                    let glyph = page.map_or("◇", |n| n.icon.as_str());
                    let Some(task) = h.task else {
                        if panes::row(ui, glyph, &h.text, false, 0.0).clicked() {
                            act = Some(LiveAct::Open(h.page, None));
                        }
                        continue;
                    };
                    let resp = panes::row(ui, " ", &h.text, false, 0.0);
                    let mark = Rect::from_center_size(
                        pos2(resp.rect.left() + 16.0, resp.rect.center().y),
                        vec2(16.0, 16.0),
                    );
                    panes::todo_mark(ui, mark, h.done);
                    if resp.clicked() {
                        let on_mark = resp
                            .interact_pointer_pos()
                            .is_some_and(|p| p.x < mark.right() + 6.0);
                        act = Some(if on_mark {
                            LiveAct::Toggle(h.page, task)
                        } else {
                            LiveAct::Open(h.page, Some(task))
                        });
                    }
                    if let Some(n) = page {
                        resp.tip(&n.title);
                    }
                }
            });
    });
    (changed, act)
}
