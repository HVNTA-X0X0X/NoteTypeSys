//! Tile boards: small boards of notes, checklists and links in columns, moved by dragging.

use crate::ui::spoken::Tip as _;
use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};
use uuid::Uuid;

use super::icons::{IconKind, paint_icon};
use super::knowledge_panes as panes;
use super::knowledge_standalone::tint_colors;
use super::nsm::{self, ButtonVariant};
use super::theme::*;
use crate::engine::knowledge_inline::{LinkTarget, parse};
use crate::engine::knowledge_standalone::{
    CategoryTint, KnowledgeSpace, TileBoard, TileBoardTemplate, TileCard, TileCheckItem, TileKind,
};

const GAP: f32 = 16.0;
const PAD: f32 = 16.0;

/// A tile being dragged by its header.
#[derive(Clone, Copy)]
struct TileDrag(Uuid);

#[derive(Default)]
struct Acts {
    dirty: bool,
    remove: Option<Uuid>,
    copy: Option<Uuid>,
    follow: Option<LinkTarget>,
}

/// Moves a tile to before the `at`-th tile of a column, counted without the tile itself.
fn place(board: &mut TileBoard, id: Uuid, column: usize, at: usize) -> bool {
    let Some(from) = board.tiles.iter().position(|t| t.id == id) else {
        return false;
    };
    let before: Vec<Uuid> = board.tiles.iter().map(|t| t.id).collect();
    let mut tile = board.tiles.remove(from);
    let old = std::mem::replace(&mut tile.column, column);
    let columns = board.columns.max(1);
    let to = board
        .tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.column % columns == column)
        .map(|(i, _)| i)
        .nth(at)
        .unwrap_or(board.tiles.len());
    board.tiles.insert(to, tile);
    old != column || before != board.tiles.iter().map(|t| t.id).collect::<Vec<_>>()
}

fn kind_name(kind: TileKind) -> &'static str {
    match kind {
        TileKind::Note => "Note",
        TileKind::Checklist => crate::i18n::say("Checklist"),
        TileKind::Links => "Links",
    }
}

/// What a typed or pasted address points at, and how it is shown.
fn link_from(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let link = parse(text).into_iter().find(|s| s.style.link.is_some());
    match link.map(|s| (s.text, s.style.link)) {
        Some((label, Some(LinkTarget::Url(url)))) => {
            let host = url
                .split("://")
                .nth(1)
                .and_then(|r| r.split('/').next())
                .unwrap_or(&url)
                .trim_start_matches("www.");
            let label = if label == url { host.into() } else { label };
            Some((label, url))
        }
        Some((label, Some(LinkTarget::Page(title)))) => Some((label, format!("[[{title}]]"))),
        _ if text.contains('.') && !text.contains(' ') => {
            Some((text.to_owned(), format!("https://{text}")))
        }
        _ => Some((text.to_owned(), format!("[[{text}]]"))),
    }
}

fn target_of(address: &str) -> LinkTarget {
    match address
        .trim()
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"))
    {
        Some(title) => LinkTarget::Page(title.trim().to_owned()),
        None => LinkTarget::Url(address.trim().to_owned()),
    }
}

fn checklist(ui: &mut Ui, tile: &mut TileCard, ink: Color32, width: f32, acts: &mut Acts) {
    let tile_id = tile.id;
    let field = |i: usize| Id::unique(("kt_item", tile_id, i));
    let (mut add_after, mut remove) = (None, None);
    ui.spacing_mut().item_spacing.y = 4.0;
    for (i, item) in tile.checklist.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if nsm::checkbox(ui, ("kt_check", tile_id, i), &mut item.done, "").changed() {
                acts.dirty = true;
            }
            let has_focus = ui.memory(|m| m.has_focus(field(i)));
            if has_focus {
                if ui.input_mut(|k| k.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                    add_after = Some(i);
                }
                if item.text.is_empty() && ui.input(|k| k.key_pressed(Key::Backspace)) {
                    remove = Some(i);
                }
            }
            let mut text = line_edit(&mut item.text)
                .id(field(i))
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .font(FontId::proportional(13.0))
                .text_color(if item.done {
                    ink.gamma_multiply(0.55)
                } else {
                    ink
                })
                .desired_width(width - 32.0);
            text = text.hint_text(crate::i18n::say("To do"));
            let resp = ui.add(text);
            if item.done && !item.text.is_empty() && !has_focus {
                let galley =
                    ui.painter()
                        .layout_no_wrap(item.text.clone(), FontId::proportional(13.0), ink);
                let end = (resp.rect.left() + galley.size().x).min(resp.rect.right());
                ui.painter().hline(
                    resp.rect.left()..=end,
                    resp.rect.center().y,
                    Stroke::new(1.0_f32, ink.gamma_multiply(0.55)),
                );
            }
            acts.dirty |= resp.changed();
        });
    }
    let focus = |ui: &Ui, i: usize| ui.memory_mut(|m| m.request_focus(field(i)));
    if let Some(i) = add_after {
        tile.checklist.insert(i + 1, TileCheckItem::default());
        focus(ui, i + 1);
        acts.dirty = true;
    }
    if let Some(i) = remove {
        tile.checklist.remove(i);
        focus(ui, i.saturating_sub(1));
        acts.dirty = true;
    }
    if quiet_button(ui, crate::i18n::say("Add item"), ink).clicked() {
        tile.checklist.push(TileCheckItem::default());
        focus(ui, tile.checklist.len() - 1);
        acts.dirty = true;
    }
}

fn quiet_button(ui: &mut Ui, label: &str, ink: Color32) -> egui::Response {
    let text = RichText::new(format!("+  {label}"))
        .size(12.5)
        .color(ink.gamma_multiply(0.7));
    ui.add(
        egui::Button::new(text)
            .frame(false)
            .min_size(vec2(0.0, 28.0)),
    )
}

fn links(ui: &mut Ui, tile: &mut TileCard, ink: Color32, width: f32, acts: &mut Acts) {
    let mut remove = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    for (i, (label, address)) in tile.links.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
        let over = ui.rect_contains_pointer(r);
        if over {
            ui.painter()
                .rect_filled(r.expand2(vec2(8.0, 0.0)), 8, ink.gamma_multiply(0.07));
        }
        let web = !address.trim_start().starts_with("[[");
        let icon = Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), vec2(15.0, 15.0));
        paint_icon(
            ui.painter(),
            icon,
            if web { IconKind::Globe } else { IconKind::Page },
            ink.gamma_multiply(0.7),
        );
        let text = Rect::from_min_max(
            pos2(r.left() + 24.0, r.top()),
            pos2(r.right() - 24.0, r.bottom()),
        );
        panes::elided(ui, text, label, FontId::proportional(13.0), ink);
        if over {
            let x = Rect::from_center_size(pos2(r.right() - 8.0, r.center().y), vec2(20.0, 20.0));
            let xr = ui.interact(x, resp.id.with("x"), Sense::click());
            paint_icon(
                ui.painter(),
                x.shrink(5.0),
                IconKind::Close,
                ink.gamma_multiply(if xr.hovered() { 1.0 } else { 0.5 }),
            );
            if xr.tip("Remove link").clicked() {
                remove = Some(i);
                continue;
            }
        }
        if resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .tip(address)
            .clicked()
        {
            acts.follow = Some(target_of(address));
        }
    }
    if let Some(i) = remove {
        tile.links.remove(i);
        acts.dirty = true;
    }
    let field = Id::unique(("kt_link", tile.id));
    let mut draft = ui.data(|d| d.get_temp::<String>(field)).unwrap_or_default();
    ui.add_space(4.0);
    let resp = ui.add(
        line_edit(&mut draft)
            .id(field)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .font(FontId::proportional(13.0))
            .text_color(ink)
            .hint_text(crate::i18n::say("Page name or web address"))
            .desired_width(width),
    );
    if resp.lost_focus()
        && ui.input(|i| i.key_pressed(Key::Enter))
        && let Some(link) = link_from(&draft)
    {
        tile.links.push(link);
        draft.clear();
        acts.dirty = true;
        resp.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(field, draft));
}

fn tile_menu(ui: &mut Ui, tile: &mut TileCard, acts: &mut Acts) {
    ui.set_min_width(176.0);
    for kind in [TileKind::Note, TileKind::Checklist, TileKind::Links] {
        if ui
            .selectable_label(tile.kind == kind, kind_name(kind))
            .clicked()
        {
            tile.kind = kind;
            acts.dirty = true;
            ui.close();
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for t in CategoryTint::ALL {
            let (r, resp) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::click());
            let (_, bar, _) = tint_colors(t, is_dark());
            let size = if resp.hovered() || tile.tint == t {
                7.5
            } else {
                6.0
            };
            ui.painter().circle_filled(r.center(), size, bar);
            if resp.tip(crate::i18n::say(t.label())).clicked() {
                tile.tint = t;
                acts.dirty = true;
            }
        }
    });
    ui.separator();
    if ui.button(crate::i18n::say("Duplicate")).clicked() {
        acts.copy = Some(tile.id);
        ui.close();
    }
    if ui
        .button(RichText::new(crate::i18n::say("Delete")).color(status_danger()))
        .clicked()
    {
        acts.remove = Some(tile.id);
        ui.close();
    }
}

fn tile(ui: &mut Ui, tile: &mut TileCard, width: f32, acts: &mut Acts) -> Rect {
    let (fill, bar, ink) = tint_colors(tile.tint, is_dark());
    let held = egui::DragAndDrop::payload::<TileDrag>(ui.ctx()).is_some_and(|d| d.0 == tile.id);
    let shown = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, bar.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(PAD as i8))
        .show(ui, |ui| {
            if held {
                ui.multiply_opacity(0.35);
            }
            // Two points of outline.
            let w = width - 2.0 * PAD - 2.0;
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (grip, _) = ui.allocate_exact_size(vec2(12.0, 24.0), Sense::hover());
                let hold = ui.interact(
                    grip.expand2(vec2(6.0, 2.0)),
                    Id::unique(("kt_grip", tile.id)),
                    Sense::click_and_drag(),
                );
                let k = super::motion::hover_fade(ui.ctx(), hold.id, hold.hovered());
                for n in 0..6 {
                    let at = grip.left_center()
                        + vec2((n % 2) as f32 * 5.0 + 1.0, (n / 2) as f32 * 5.0 - 5.0);
                    ui.painter()
                        .circle_filled(at, 1.25, ink.gamma_multiply(0.35 + 0.5 * k));
                }
                if hold.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), TileDrag(tile.id));
                }
                hold.on_hover_cursor(CursorIcon::Grab);
                let title = ui.add(
                    line_edit(&mut tile.title)
                        .font(FontId::new(14.0, semibold_family()))
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .text_color(ink)
                        .hint_text(crate::i18n::say("Title"))
                        .desired_width((w - 120.0).max(48.0)),
                );
                acts.dirty |= title.changed();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                    ui.menu_button(RichText::new("⋯").size(15.0).color(ink), |ui| {
                        tile_menu(ui, tile, acts);
                    });
                    let icon = if tile.collapsed {
                        "chevron-right"
                    } else {
                        "chevron-down"
                    };
                    let (r, fold) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    super::live_icons::paint(
                        ui,
                        fold.id,
                        r.shrink(5.0),
                        icon,
                        ink.gamma_multiply(0.7),
                    );
                    let tip = if tile.collapsed {
                        crate::i18n::say("Show")
                    } else {
                        crate::i18n::say("Fold away")
                    };
                    if fold.tip(tip).clicked() {
                        tile.collapsed = !tile.collapsed;
                        acts.dirty = true;
                    }
                    if tile.kind == TileKind::Checklist && !tile.checklist.is_empty() {
                        let done = tile.checklist.iter().filter(|i| i.done).count();
                        ui.label(
                            RichText::new(format!("{done}/{}", tile.checklist.len()))
                                .size(12.0)
                                .color(ink.gamma_multiply(0.7)),
                        );
                    }
                });
            });
            if tile.collapsed {
                return;
            }
            ui.add_space(8.0);
            match tile.kind {
                TileKind::Note => {
                    let note = ui.add(
                        egui::TextEdit::multiline(&mut tile.body)
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .font(FontId::proportional(13.0))
                            .text_color(ink)
                            .desired_rows(3)
                            .desired_width(w)
                            .hint_text(crate::i18n::say("Write something")),
                    );
                    acts.dirty |= note.changed();
                }
                TileKind::Checklist => checklist(ui, tile, ink, w, acts),
                TileKind::Links => links(ui, tile, ink, w, acts),
            }
        });
    shown.response.rect
}

/// The row of boards, and the menu that adds one.
fn boards_row(ui: &mut Ui, ks: &mut KnowledgeSpace) {
    let mut add = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if ks.tile_boards.len() > 1 {
            for b in &ks.tile_boards {
                let on = ks.active_tile_board_id == Some(b.id);
                if super::widgets::tool_chip(ui, &b.name, on).clicked() {
                    ks.active_tile_board_id = Some(b.id);
                }
            }
        }
        let new = nsm::button(
            ui,
            "kt_new_board",
            Some(IconKind::Plus),
            crate::i18n::say("New board"),
            ButtonVariant::Ghost,
            28.0,
        );
        egui::Popup::menu(&new).show(|ui| {
            ui.set_min_width(200.0);
            if ui.button(crate::i18n::say("Empty board")).clicked() {
                add = Some(TileBoard {
                    name: crate::i18n::say("New board").into(),
                    ..Default::default()
                });
                ui.close();
            }
            ui.separator();
            for t in TileBoardTemplate::ALL {
                if ui.button(crate::i18n::say(t.label())).clicked() {
                    add = Some(TileBoard::from_template(t));
                    ui.close();
                }
            }
        });
    });
    if let Some(b) = add {
        ks.active_tile_board_id = Some(b.id);
        ks.tile_boards.push(b);
        ks.dirty = true;
    }
}

pub fn show(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    if ks.tile_boards.is_empty() {
        ks.tile_boards.push(TileBoard::default());
    }
    if ks
        .active_tile_board_id
        .is_none_or(|id| !ks.tile_boards.iter().any(|b| b.id == id))
    {
        ks.active_tile_board_id = Some(ks.tile_boards[0].id);
    }
    let mut acts = Acts::default();
    let mut delete = false;
    Frame::new()
        .inner_margin(super::knowledge_standalone::SCREEN_MARGIN)
        .show(ui, |ui| {
            let inner = (width - 48.0).max(360.0);
            ui.set_width(inner);
            let id = ks.active_tile_board_id;
            let several = ks.tile_boards.len() > 1;
            if let Some(board) = ks.tile_boards.iter_mut().find(|b| Some(b.id) == id) {
                ui.horizontal(|ui| {
                    let name = ui.add(
                        line_edit(&mut board.name)
                            .font(FontId::new(
                                super::knowledge_standalone::SCREEN_TITLE,
                                display_family(),
                            ))
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .hint_text(crate::i18n::say("Board name"))
                            .desired_width((inner - 280.0).max(160.0)),
                    );
                    acts.dirty |= name.changed();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let new = nsm::button(
                            ui,
                            "kt_add",
                            Some(IconKind::Plus),
                            crate::i18n::say("Add tile"),
                            ButtonVariant::Primary,
                            32.0,
                        );
                        egui::Popup::menu(&new).show(|ui| {
                            ui.set_min_width(160.0);
                            for kind in [TileKind::Note, TileKind::Checklist, TileKind::Links] {
                                if ui.button(kind_name(kind)).clicked() {
                                    let n = board.tiles.len();
                                    let columns = board.columns.max(1);
                                    // The shortest column takes the new tile.
                                    let column = (0..columns)
                                        .min_by_key(|c| {
                                            board
                                                .tiles
                                                .iter()
                                                .filter(|t| t.column % columns == *c)
                                                .count()
                                        })
                                        .unwrap_or(0);
                                    board.tiles.push(TileCard {
                                        title: String::new(),
                                        column,
                                        tint: CategoryTint::ALL[n % CategoryTint::ALL.len()],
                                        kind,
                                        ..Default::default()
                                    });
                                    acts.dirty = true;
                                    ui.close();
                                }
                            }
                        });
                        ui.add_space(8.0);
                        ui.menu_button(RichText::new("⋯").size(16.0), |ui| {
                            ui.set_min_width(168.0);
                            for n in 1..=4usize {
                                let label = if n == 1 {
                                    crate::i18n::say("1 column").to_owned()
                                } else {
                                    crate::ui::count_of(n, "column")
                                };
                                if ui.selectable_label(board.columns == n, label).clicked() {
                                    board.columns = n;
                                    acts.dirty = true;
                                    ui.close();
                                }
                            }
                            if several {
                                ui.separator();
                                let danger = RichText::new(crate::i18n::say("Delete board"))
                                    .color(status_danger());
                                ui.menu_button(danger, |ui| {
                                    if ui
                                        .button(crate::i18n::say("Delete it with all its tiles"))
                                        .clicked()
                                    {
                                        delete = true;
                                        ui.close();
                                    }
                                });
                            }
                        });
                    });
                });
            }
            ui.add_space(8.0);
            boards_row(ui, ks);
            ui.add_space(16.0);
            let id = ks.active_tile_board_id;
            if let Some(board) = ks.tile_boards.iter_mut().find(|b| Some(b.id) == id) {
                columns(ui, board, inner, &mut acts);
            }
        });
    if delete {
        ks.tile_boards
            .retain(|b| Some(b.id) != ks.active_tile_board_id);
        ks.active_tile_board_id = ks.tile_boards.first().map(|b| b.id);
        acts.dirty = true;
    }
    ks.dirty |= acts.dirty;
    if let Some(l) = acts.follow {
        panes::follow(ks, ui.ctx(), l);
    }
}

fn columns(ui: &mut Ui, board: &mut TileBoard, width: f32, acts: &mut Acts) {
    let count = board.columns.clamp(1, 4);
    let fits = (width - GAP * (count - 1) as f32) / count as f32;
    let col_w = fits.max(200.0);
    let dragged = egui::DragAndDrop::payload::<TileDrag>(ui.ctx()).map(|d| d.0);
    let mut drop = None;
    ScrollArea::new([fits < col_w, true])
        .id_salt(("kt_scroll", board.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let area = ui.max_rect();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for c in 0..count {
                    let mut rows: Vec<Rect> = Vec::new();
                    let column = ui
                        .allocate_ui_with_layout(
                            vec2(col_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(col_w);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for t in &mut board.tiles {
                                    if t.column % count != c {
                                        continue;
                                    }
                                    let other = dragged != Some(t.id);
                                    let r = ui.push_id(t.id, |ui| tile(ui, t, col_w, acts)).inner;
                                    if other {
                                        rows.push(r);
                                    }
                                    ui.add_space(GAP);
                                }
                            },
                        )
                        .response
                        .rect;
                    let (Some(id), Some(p)) = (dragged, ui.ctx().pointer_interact_pos()) else {
                        continue;
                    };
                    if !column.expand2(vec2(GAP * 0.5, 0.0)).x_range().contains(p.x) {
                        continue;
                    }
                    let at = rows.iter().filter(|r| p.y > r.center().y).count();
                    let y = match rows.get(at) {
                        Some(r) => r.top() - GAP * 0.5,
                        None => rows.last().map_or(area.top(), |r| r.bottom() + GAP * 0.5),
                    };
                    let line = Rect::from_min_max(
                        pos2(column.left(), y - 1.5),
                        pos2(column.left() + col_w, y + 1.5),
                    );
                    ui.painter().rect_filled(line, 2, accent_color());
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    if ui.input(|i| i.pointer.any_released()) {
                        drop = Some((id, c, at));
                    }
                }
            });
            if board.tiles.is_empty() {
                let text = crate::i18n::say(
                    "Notes, checklists and links side by side. Drag them where they fit.",
                );
                if super::empty::show(
                    ui,
                    IconKind::StickyNote,
                    crate::i18n::say("A board for loose ideas"),
                    text,
                    Some(crate::i18n::say("Add a note")),
                ) {
                    board.tiles.push(TileCard {
                        title: String::new(),
                        ..Default::default()
                    });
                    acts.dirty = true;
                }
            }
        });
    if let Some((id, column, at)) = drop {
        egui::DragAndDrop::clear_payload(ui.ctx());
        acts.dirty |= place(board, id, column, at);
    }
    if let Some(id) = acts.copy
        && let Some(i) = board.tiles.iter().position(|t| t.id == id)
    {
        let mut copy = board.tiles[i].clone();
        copy.id = Uuid::new_v4();
        board.tiles.insert(i + 1, copy);
        acts.dirty = true;
    }
    if let Some(id) = acts.remove {
        board.tiles.retain(|t| t.id != id);
        acts.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_lands_where_it_is_dropped() {
        let mut b = TileBoard {
            columns: 2,
            tiles: (0..4)
                .map(|i| TileCard {
                    title: i.to_string(),
                    column: i % 2,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let order = |b: &TileBoard, c: usize| -> String {
            b.tiles
                .iter()
                .filter(|t| t.column == c)
                .map(|t| t.title.as_str())
                .collect()
        };
        let first = b.tiles[0].id;
        assert!(place(&mut b, first, 1, 1));
        assert_eq!((order(&b, 0), order(&b, 1)), ("2".into(), "103".into()));
        assert!(place(&mut b, first, 0, 9));
        assert_eq!((order(&b, 0), order(&b, 1)), ("20".into(), "13".into()));
        assert!(!place(&mut b, first, 0, 1), "already there");
    }

    #[test]
    fn typed_links_become_pages_or_addresses() {
        let l = |t: &str| link_from(t).unwrap();
        assert_eq!(
            l("https://www.a.b/c"),
            ("a.b".into(), "https://www.a.b/c".into())
        );
        assert_eq!(l("a.b/c"), ("a.b/c".into(), "https://a.b/c".into()));
        assert_eq!(
            l("[[Plan|the plan]]"),
            ("the plan".into(), "[[Plan]]".into())
        );
        assert_eq!(l("Weekly Plan").1, "[[Weekly Plan]]");
        assert_eq!(target_of("[[Plan]]"), LinkTarget::Page("Plan".into()));
        assert!(link_from("  ").is_none());
    }
}
