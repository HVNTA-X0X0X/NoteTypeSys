//! Selecting things in Documents and moving them about, as in the Finder: click, Ctrl and Shift, a
//! frame drawn around several, the keyboard, and dragging onto folders, the path and the sidebar.
//! Icons, List and Columns share it.

use egui::{Color32, Id, Key, Pos2, Rect, Response, Sense, Stroke, Ui, vec2};
use uuid::Uuid;

use super::state::{LibrarySection, NoteSysApp, Undo};
use super::theme::{accent_color, text_primary, text_secondary};
use super::{library_finder, motion, surfaces, widgets};
use crate::model::library::Folder;

/// A folder that is hovered this long with something in hand opens by itself.
const SPRING_SECS: f64 = 0.75;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Folder(Uuid),
    Note(Uuid),
}

/// Where dragged things can be put.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// `None` is the top level.
    Folder(Option<Uuid>),
    Favorites,
    Trash,
}

#[derive(Default)]
pub struct Pick {
    pub selected: Vec<Item>,
    /// Where a range that is made with Shift starts.
    anchor: Option<Item>,
    /// Everything in this place in the order it is shown, and how many are side by side.
    order: Vec<Item>,
    columns: usize,
    place: Option<(LibrarySection, Option<Uuid>)>,
    /// What is on the screen in this frame.
    seen: Vec<(Item, Rect)>,
    /// And in the one before.
    before: Vec<(Item, Rect)>,
    targets: Vec<(Rect, Target)>,
    /// The corner where a frame was begun, and what was selected before.
    marquee: Option<(Pos2, Vec<Item>)>,
    drag: Option<Vec<Item>>,
    spring: Option<(Uuid, f64)>,
    /// Scroll here: `true` if it was the keyboard that moved the selection.
    reveal: bool,
    hovered: Option<Item>,
    /// Where the items are on the screen.
    content: Option<Rect>,
    /// The folder that is chosen in "Move to".
    move_to: Option<(Vec<Item>, Option<Uuid>)>,
    /// Where things were before they were moved: their folder, and whether in the Trash.
    back: Vec<(Item, Option<Uuid>, bool)>,
}

impl Pick {
    pub fn has(&self, item: Item) -> bool {
        self.selected.contains(&item)
    }

    pub fn only(&mut self, item: Item) {
        self.selected.clear();
        self.selected.push(item);
        self.anchor = Some(item);
    }

    /// Takes the selection in the hand, or `item` alone if it is not part of it.
    fn lift(&mut self, item: Item) {
        if !self.has(item) {
            self.only(item);
        }
        self.drag = Some(self.selected.clone());
    }

    fn toggle(&mut self, item: Item) {
        match self.selected.iter().position(|i| *i == item) {
            Some(at) => {
                self.selected.remove(at);
            }
            None => self.selected.push(item),
        }
        self.anchor = Some(item);
    }

    /// Everything from the anchor to `item`.
    fn range(&mut self, item: Item) {
        let shown: Vec<Item> = if self.order.is_empty() {
            self.seen.iter().map(|(i, _)| *i).collect()
        } else {
            self.order.clone()
        };
        let at = |i: Item| shown.iter().position(|x| *x == i);
        match (self.anchor.and_then(at), at(item)) {
            (Some(a), Some(b)) => self.selected = shown[a.min(b)..=a.max(b)].to_vec(),
            _ => self.only(item),
        }
    }

    /// Moves the selection by `by` places, for the arrow keys.
    fn step(&mut self, by: isize, extend: bool) {
        if self.order.is_empty() {
            return;
        }
        let last = self.order.len() as isize - 1;
        let from = self
            .selected
            .last()
            .and_then(|i| self.order.iter().position(|x| x == i));
        let to = from.map_or(0, |f| (f as isize + by).clamp(0, last)) as usize;
        let item = self.order[to];
        if extend {
            let anchor = self.anchor;
            self.range(item);
            // The one the next step goes on from stays last.
            self.selected.retain(|i| *i != item);
            self.selected.push(item);
            self.anchor = anchor;
        } else {
            self.only(item);
        }
        self.reveal = true;
    }
}

/// Whether `folder` is `inside` or lies somewhere in it.
fn lies_in(folders: &[Folder], folder: Uuid, inside: Uuid) -> bool {
    let mut at = Some(folder);
    for _ in 0..64 {
        let Some(id) = at else { return false };
        if id == inside {
            return true;
        }
        at = folders
            .iter()
            .find(|f| f.id == id)
            .and_then(|f| f.parent_id);
    }
    true
}

fn place_of(app: &NoteSysApp, item: Item) -> Option<(Option<Uuid>, bool)> {
    match item {
        Item::Folder(id) => {
            let f = app.library.folders.iter().find(|f| f.id == id)?;
            Some((f.parent_id, f.trashed))
        }
        Item::Note(id) => {
            let n = app.library.notebooks.iter().find(|n| n.id == id)?;
            Some((n.folder_id, n.trashed))
        }
    }
}

fn name_of(app: &NoteSysApp, item: Item) -> String {
    match item {
        Item::Folder(id) => {
            let f = app.library.folders.iter().find(|f| f.id == id);
            f.map(|f| f.name.clone())
        }
        Item::Note(id) => {
            let n = app.library.notebooks.iter().find(|n| n.id == id);
            n.map(|n| n.title.clone())
        }
    }
    .unwrap_or_default()
}

fn how_many(app: &NoteSysApp, items: &[Item]) -> String {
    match items {
        [one] => format!("\u{201c}{}\u{201d}", name_of(app, *one)),
        _ => crate::i18n::fill("{} items", &[&items.len()]),
    }
}

/// Whether `items` can go there: not where they all are, and no folder into itself.
fn accepts(app: &NoteSysApp, items: &[Item], target: Target) -> bool {
    let Target::Folder(to) = target else {
        return true;
    };
    let folders = &app.library.folders;
    let into_itself = items.iter().any(|i| match (i, to) {
        (Item::Folder(id), Some(to)) => lies_in(folders, to, *id),
        _ => false,
    });
    !into_itself
        && items
            .iter()
            .any(|i| place_of(app, *i).is_some_and(|(at, _)| at != to))
}

fn set_folder(app: &mut NoteSysApp, item: Item, to: Option<Uuid>) {
    match item {
        Item::Folder(id) => {
            if let Some(f) = app.library.folders.iter_mut().find(|f| f.id == id) {
                f.parent_id = to;
            }
        }
        Item::Note(id) => {
            if let Some(n) = app.library.notebooks.iter_mut().find(|n| n.id == id) {
                n.folder_id = to;
            }
            // The notebook knows its folder too. An open one is saved with it.
            if let Some(doc) = app.open_docs.iter_mut().find(|d| d.notebook.id == id) {
                doc.notebook.folder_id = to;
                doc.dirty = true;
            } else {
                super::library_view::patch_notebook_archive_async(id, move |nb| {
                    nb.folder_id = to;
                });
            }
        }
    }
}

fn set_trashed(app: &mut NoteSysApp, item: Item, on: bool) {
    match item {
        Item::Folder(id) => {
            if let Some(f) = app.library.folders.iter_mut().find(|f| f.id == id) {
                f.trashed = on;
            }
        }
        Item::Note(id) => {
            if let Some(n) = app.library.notebooks.iter_mut().find(|n| n.id == id) {
                n.trashed = on;
            }
        }
    }
}

/// Puts `items` into a folder, the favorites or the Trash. Undo brings them back.
pub fn put(app: &mut NoteSysApp, items: &[Item], target: Target) {
    let items: Vec<Item> = items
        .iter()
        .copied()
        .filter(|i| place_of(app, *i).is_some())
        .collect();
    if items.is_empty() || !accepts(app, &items, target) {
        return;
    }
    let what = how_many(app, &items);
    if target == Target::Favorites {
        for item in &items {
            match item {
                Item::Folder(id) => {
                    if let Some(f) = app.library.folders.iter_mut().find(|f| f.id == *id) {
                        f.favorite = true;
                    }
                }
                Item::Note(id) => {
                    if let Some(n) = app.library.notebooks.iter_mut().find(|n| n.id == *id) {
                        n.favorite = true;
                    }
                }
            }
        }
        app.persist_library();
        app.notify(crate::i18n::fill("{what} added to Favorites", &[&what]));
        return;
    }
    let back = items
        .iter()
        .filter_map(|i| place_of(app, *i).map(|(at, trashed)| (*i, at, trashed)))
        .collect();
    let told = match target {
        Target::Folder(to) => {
            for item in &items {
                if place_of(app, *item).is_some_and(|(at, _)| at != to) {
                    set_folder(app, *item, to);
                }
            }
            let to = to.map_or(crate::i18n::say("Documents").to_owned(), |id| {
                name_of(app, Item::Folder(id))
            });
            crate::i18n::fill("{what} moved to “{to}”", &[&what, &to])
        }
        _ => {
            for item in &items {
                set_trashed(app, *item, true);
            }
            crate::i18n::fill("{what} moved to Trash", &[&what])
        }
    };
    let pick = &mut app.library_ui.pick;
    pick.back = back;
    pick.selected.clear();
    app.persist_library();
    app.notify_undoable(told, Undo::Items);
}

/// Undoes the last [`put`].
pub fn take_back(ctx: &egui::Context, app: &mut NoteSysApp) {
    for (item, folder, trashed) in std::mem::take(&mut app.library_ui.pick.back) {
        if place_of(app, item).is_some_and(|(at, _)| at != folder) {
            set_folder(app, item, folder);
        }
        if place_of(app, item).is_some_and(|(_, now)| now != trashed) {
            super::dust::gather(ctx, dust_key(item));
        }
        set_trashed(app, item, trashed);
    }
    app.persist_library();
}

/// Call before the items in `content` are drawn. `order` is `None` where columns lie side by side.
pub fn begin(app: &mut NoteSysApp, content: Rect, order: Option<Vec<Item>>, columns: usize) {
    let place = (app.library_ui.section, app.library_ui.current_folder_id);
    let pick = &mut app.library_ui.pick;
    pick.content = Some(content);
    if pick.place != Some(place) && order.is_some() {
        // Another folder. What was selected stays behind, unless it is being carried.
        pick.selected.clear();
        pick.anchor = None;
        pick.marquee = None;
    }
    pick.place = Some(place);
    if let Some(order) = &order {
        pick.selected.retain(|i| order.contains(i));
    }
    pick.order = order.unwrap_or_default();
    pick.columns = columns.max(1);
}

/// The space behind the items: a click there selects nothing, and a drag draws a frame.
pub fn background(ui: &Ui, app: &mut NoteSysApp) {
    if motion::touch(ui.ctx()) {
        return;
    }
    let id = ui.scope_id().with("library_background");
    let resp = ui.interact(ui.clip_rect(), id, Sense::click_and_drag());
    let adds = ui.input(|i| i.modifiers.command || i.modifiers.shift);
    let pick = &mut app.library_ui.pick;
    if resp.clicked() && !adds {
        pick.selected.clear();
        pick.anchor = None;
    }
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        // In a slow frame a press and its first movement come together. What counts is where it was
        // pressed.
        let under = pick.before.iter().rev().find(|(_, r)| r.contains(at));
        if let Some((item, _)) = under.copied() {
            pick.lift(item);
            return;
        }
        let kept = if adds {
            pick.selected.clone()
        } else {
            Vec::new()
        };
        pick.marquee = Some((at, kept));
    }
}

/// What an item can feel. A finger scrolls, so it does not drag.
pub fn sense(ui: &Ui) -> Sense {
    if motion::touch(ui.ctx()) {
        Sense::click()
    } else {
        Sense::click_and_drag()
    }
}

/// Selects and drags one item. Returns whether it shall open.
pub fn item(ui: &Ui, app: &mut NoteSysApp, resp: &Response, item: Item, face: Rect) -> bool {
    let ctx = ui.ctx();
    let movable = matches!(
        app.library_ui.section,
        LibrarySection::Documents | LibrarySection::Favorites
    );
    let pick = &mut app.library_ui.pick;
    let columns = pick.columns;
    let face = face.intersect(ui.clip_rect());
    if resp.hovered() {
        pick.hovered = Some(item);
    }
    pick.seen.push((item, face));
    if let Item::Folder(id) = item
        && movable
    {
        pick.targets.push((face, Target::Folder(Some(id))));
    }
    if pick.reveal {
        // The rows out of sight are not laid out: from one that is, count to where it must be.
        let at = |i: &Item| pick.order.iter().position(|x| x == i);
        if let Some(wanted) = pick.selected.last()
            && let (Some(to), Some(here)) = (at(wanted), at(&item))
        {
            let rows = (to / columns) as f32 - (here / columns) as f32;
            let row = resp.rect.height() + if columns > 1 { 100.0 } else { 0.0 };
            ui.scroll_to_rect(
                resp.rect.translate(vec2(0.0, rows * row)).expand(12.0),
                None,
            );
            pick.reveal = false;
        }
    }
    let (command, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
    let mut open = false;
    if resp.clicked() {
        if command {
            pick.toggle(item);
        } else if shift {
            pick.range(item);
        } else if motion::touch(ctx) {
            open = true;
        } else {
            pick.only(item);
        }
    }
    if resp.double_clicked() && !command && !shift {
        open = true;
    }
    if resp.secondary_clicked() && !pick.has(item) {
        pick.only(item);
    }
    if movable && resp.drag_started_by(egui::PointerButton::Primary) {
        pick.lift(item);
    }
    open
}

/// Paints that an item is selected. Call before the item itself is painted.
pub fn paint(ui: &Ui, app: &NoteSysApp, item: Item, face: Rect) {
    let ctx = ui.ctx();
    let pick = &app.library_ui.pick;
    let carried = pick.drag.as_ref().is_some_and(|d| d.contains(&item));
    let on = motion::tween(
        ctx,
        Id::unique(("library_picked", item)),
        f32::from(u8::from(pick.has(item))),
        0.12,
        motion::EASE_OUT,
    );
    if on > 0.01 {
        let seen = on * if carried { 0.5 } else { 1.0 };
        ui.painter()
            .rect_filled(face, 14.0, accent_color().gamma_multiply(0.16 * seen));
        ui.painter().rect_stroke(
            face,
            14.0,
            Stroke::new(1.5_f32, accent_color().gamma_multiply(0.7 * seen)),
            egui::StrokeKind::Inside,
        );
    }
}

/// Something that takes what is dropped on it. Call every frame.
pub fn target(app: &mut NoteSysApp, rect: Rect, target: Target) {
    app.library_ui.pick.targets.push((rect, target));
}

/// Call after everything in a frame: the keyboard, the frame, and what is being carried.
pub fn end(ctx: &egui::Context, app: &mut NoteSysApp) {
    if let Some(content) = app.library_ui.pick.content.take() {
        draw_frame(ctx, app, content);
        carry(ctx, app, content);
        keys(ctx, app);
    }
    move_sheet(ctx, app);
    let pick = &mut app.library_ui.pick;
    pick.hovered = None;
    pick.before = std::mem::take(&mut pick.seen);
    pick.targets.clear();
}

fn draw_frame(ctx: &egui::Context, app: &mut NoteSysApp, content: Rect) {
    let pick = &mut app.library_ui.pick;
    let Some((from, kept)) = &pick.marquee else {
        return;
    };
    let (down, at) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
    let Some(at) = at else { return };
    let area = Rect::from_two_pos(*from, at).intersect(content);
    let mut now = kept.clone();
    for (item, rect) in &pick.seen {
        if rect.intersects(area) && !now.contains(item) {
            now.push(*item);
        }
    }
    pick.selected = now;
    if !down {
        pick.anchor = pick.selected.first().copied();
        pick.marquee = None;
        return;
    }
    let accent = accent_color();
    let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("library_marquee"));
    let p = ctx.layer_painter(layer).with_clip_rect(content);
    p.rect_filled(area, 6.0, accent.gamma_multiply(0.12));
    let line = Stroke::new(1.0_f32, accent.gamma_multiply(0.8));
    p.rect_stroke(area, 6.0, line, egui::StrokeKind::Inside);
}

fn carry(ctx: &egui::Context, app: &mut NoteSysApp, content: Rect) {
    let Some(items) = app.library_ui.pick.drag.clone() else {
        return;
    };
    let (down, at, now, stop) = ctx.input(|i| {
        let at = i.pointer.latest_pos();
        (
            i.pointer.primary_down(),
            at,
            i.time,
            i.key_pressed(Key::Escape),
        )
    });
    let Some(at) = at.filter(|_| !stop) else {
        app.library_ui.pick.drag = None;
        app.library_ui.pick.spring = None;
        return;
    };
    // The smallest one under the pointer; open space means the folder that is open.
    let area = |r: &Rect| r.width() * r.height();
    let under = app
        .library_ui
        .pick
        .targets
        .iter()
        .filter(|(r, _)| r.contains(at))
        .min_by(|a, b| area(&a.0).total_cmp(&area(&b.0)))
        .copied();
    let here = Target::Folder(app.library_ui.current_folder_id);
    let documents = app.library_ui.section == LibrarySection::Documents;
    let place = under.or((documents && content.contains(at)).then_some((content, here)));
    let hit = place.filter(|(_, t)| accepts(app, &items, *t));

    if !down {
        app.library_ui.pick.drag = None;
        app.library_ui.pick.spring = None;
        if let Some((_, target)) = hit {
            put(app, &items, target);
        }
        return;
    }
    ctx.set_cursor_icon(if hit.is_some() {
        egui::CursorIcon::Grabbing
    } else {
        egui::CursorIcon::NoDrop
    });
    let front = egui::LayerId::new(egui::Order::Tooltip, Id::unique("library_carried"));
    let p = ctx.layer_painter(front);
    let accent = accent_color();
    let mut held = 0.0;
    // A folder opens while one waits over it, so things can go as deep as one likes.
    match under {
        Some((_, Target::Folder(Some(id)))) if !items.contains(&Item::Folder(id)) => {
            let since = match app.library_ui.pick.spring {
                Some((same, since)) if same == id => since,
                _ => {
                    app.library_ui.pick.spring = Some((id, now));
                    now
                }
            };
            held = ((now - since) / SPRING_SECS).clamp(0.0, 1.0) as f32;
            if held >= 1.0 && app.library_ui.current_folder_id != Some(id) {
                app.library_ui.section = LibrarySection::Documents;
                app.library_ui.current_folder_id = Some(id);
                app.library_ui.pick.spring = None;
            }
        }
        _ => app.library_ui.pick.spring = None,
    }
    if let Some((rect, _)) = under.filter(|u| hit == Some(*u)) {
        let rect = rect.expand(2.0 + 2.0 * held);
        p.rect_filled(rect, 14.0, accent.gamma_multiply(0.14 + 0.10 * held));
        let line = Stroke::new(2.0_f32, accent);
        p.rect_stroke(rect, 14.0, line, egui::StrokeKind::Inside);
    }
    paint_carried(ctx, &p, app, &items, at, hit.map(|(_, t)| t));
    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
}

/// A small pile at the pointer: up to three sheets, how many there are, and where they would go.
fn paint_carried(
    ctx: &egui::Context,
    p: &egui::Painter,
    app: &NoteSysApp,
    items: &[Item],
    at: Pos2,
    target: Option<Target>,
) {
    let grown = motion::tween(
        ctx,
        Id::unique("library_carried_in"),
        1.0,
        0.16,
        motion::EASE_OUT,
    );
    for (i, item) in items.iter().take(3).enumerate().rev() {
        let i = i as f32;
        let size = vec2(46.0, 56.0) * grown;
        let r = Rect::from_min_size(at + vec2(10.0 + 5.0 * i, 8.0 + 4.0 * i), size);
        let shadow = egui::Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: surfaces::SHADOW,
        };
        p.add(shadow.as_shape(r, 7));
        match item {
            Item::Folder(id) => {
                let folder = app.library.folders.iter().find(|f| f.id == *id);
                let color = folder.map_or([56, 182, 230], |f| f.color);
                let r = Rect::from_center_size(r.center(), vec2(56.0, 46.0) * grown);
                super::icons::paint_folder_art(p, r, color);
            }
            Item::Note(id) => {
                let note = app.library.notebooks.iter().find(|n| n.id == *id);
                let plain = note.is_none_or(|n| {
                    n.is_pdf_document || n.cover == crate::model::document::CoverStyle::NoCover
                });
                let color = match note {
                    Some(n) if !plain => n.cover.colors().0.to_egui(),
                    _ => Color32::WHITE,
                };
                p.rect_filled(r, 7.0, color);
            }
        }
    }
    if items.len() > 1 {
        let c = at + vec2(14.0, 10.0);
        p.circle_filled(c, 10.0, accent_color());
        let label = items.len().to_string();
        let font = egui::FontId::proportional(11.0);
        p.text(
            c,
            egui::Align2::CENTER_CENTER,
            label,
            font,
            crate::ui::theme::on_accent(),
        );
    }
    let where_to = match target {
        Some(Target::Folder(to)) => {
            let to = to.map_or(crate::i18n::say("Documents").to_owned(), |id| {
                name_of(app, Item::Folder(id))
            });
            crate::i18n::fill("Move to {to}", &[&to])
        }
        Some(Target::Favorites) => crate::i18n::say("Add to Favorites").to_owned(),
        Some(Target::Trash) => crate::i18n::say("Move to Trash").to_owned(),
        None => return,
    };
    let font = egui::FontId::proportional(12.0);
    let text = p.layout_no_wrap(where_to, font, text_primary());
    let chip = Rect::from_min_size(at + vec2(12.0, 78.0), text.size() + vec2(20.0, 10.0));
    let dark = super::theme::is_dark();
    surfaces::paint(
        p,
        chip,
        chip.height() * 0.5,
        dark,
        surfaces::Elevation::Popover,
    );
    p.galley(chip.min + vec2(10.0, 5.0), text, text_primary());
}

fn keys(ctx: &egui::Context, app: &mut NoteSysApp) {
    let busy = ctx.egui_wants_keyboard_input()
        || egui::Popup::is_any_open(ctx)
        || widgets::menu_is_open(ctx)
        || app.library_ui.pick.drag.is_some()
        || app.library_ui.pick.move_to.is_some()
        || app.library_ui.rename_target.is_some()
        || app.library_ui.move_target.is_some()
        || app.overlays_ui.new_notebook_modal.open
        || app.overlays_ui.settings_open
        || library_finder::sheet_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some());
    if busy {
        return;
    }
    let looking = super::quicklook_view::is_open(ctx);
    let pressed = |key: Key, m: egui::Modifiers| ctx.input_mut(|i| i.consume_key(m, key));
    let none = egui::Modifiers::NONE;
    let pick = &mut app.library_ui.pick;
    let (columns, before) = (pick.columns as isize, pick.selected.clone());
    if !pick.order.is_empty() {
        let all = [
            (Key::ArrowLeft, -1),
            (Key::ArrowRight, 1),
            (Key::ArrowUp, -columns),
            (Key::ArrowDown, columns),
        ];
        // Up and down turn the pages in Quick Look.
        for &(key, by) in &all[..if looking { 2 } else { 4 }] {
            if pressed(key, egui::Modifiers::SHIFT) {
                pick.step(by, true);
            } else if pressed(key, none) {
                pick.step(by, false);
            }
        }
    }
    if looking {
        // Quick Look follows the selection, as in the Finder.
        if before != pick.selected
            && let Some(Item::Note(id)) = pick.selected.last().copied()
        {
            super::quicklook_view::close_and_release();
            library_finder::toggle_quick_look(ctx, app, id);
        }
        return;
    }
    if pressed(Key::A, egui::Modifiers::COMMAND) && !pick.order.is_empty() {
        pick.selected = pick.order.clone();
    }
    if !pick.selected.is_empty() && pressed(Key::Escape, none) {
        pick.selected.clear();
    }
    let selected = pick.selected.clone();
    if selected.is_empty()
        && let Some(under) = pick.hovered
        && pressed(Key::Space, none)
    {
        look(ctx, app, &[under]);
        return;
    }
    let Some(last) = selected.last().copied() else {
        return;
    };
    let trashed = place_of(app, last).is_some_and(|(_, t)| t);
    if pressed(Key::Space, none) {
        look(ctx, app, &selected);
    }
    if trashed {
        return;
    }
    if pressed(Key::Enter, none) {
        open(app, &selected);
    } else if pressed(Key::Delete, none) || pressed(Key::Backspace, egui::Modifiers::COMMAND) {
        trash(ctx, app, &selected);
    } else if pressed(Key::F2, none) {
        rename(ctx, app, last);
    } else if pressed(Key::D, egui::Modifiers::COMMAND) {
        let notes = selected.iter().filter_map(|i| match i {
            Item::Note(id) => app.library.notebooks.iter().find(|n| n.id == *id).cloned(),
            Item::Folder(_) => None,
        });
        for note in notes.collect::<Vec<_>>() {
            super::library_view::duplicate_notebook(app, &note);
        }
    }
}

/// Puts things into the Trash, where they are seen to go.
pub fn trash(ctx: &egui::Context, app: &mut NoteSysApp, items: &[Item]) {
    scatter(ctx, app, items);
    put(app, items, Target::Trash);
}

/// Puts something into the folder around the one it is in.
pub fn move_out(app: &mut NoteSysApp, item: Item) {
    if let Some((Some(at), _)) = place_of(app, item) {
        let around = app.library.folders.iter().find(|f| f.id == at);
        let around = around.and_then(|f| f.parent_id);
        put(app, &[item], Target::Folder(around));
    }
}

/// A click without Ctrl and Shift.
pub fn plain_click(ui: &Ui) -> bool {
    ui.input(|i| !i.modifiers.command && !i.modifiers.shift)
}

fn dust_key(item: Item) -> Id {
    match item {
        Item::Folder(id) => Undo::Folder(id).key(),
        Item::Note(id) => Undo::Notebook(id).key(),
    }
}

/// What goes to the Trash falls to dust.
fn scatter(ctx: &egui::Context, app: &NoteSysApp, items: &[Item]) {
    for (item, rect) in &app.library_ui.pick.seen {
        if items.contains(item) {
            super::dust::scatter(ctx, dust_key(*item), *rect);
        }
    }
}

fn rename(ctx: &egui::Context, app: &mut NoteSysApp, item: Item) {
    match item {
        Item::Note(id) => {
            app.library_ui.rename_target = Some((id, false, name_of(app, item)));
        }
        Item::Folder(id) => {
            if let Some(f) = app.library.folders.iter().find(|f| f.id == id) {
                library_finder::open_edit_folder_modal(ctx, f);
            }
        }
    }
}

fn open(app: &mut NoteSysApp, items: &[Item]) {
    if let [Item::Folder(id)] = items {
        app.library_ui.current_folder_id = Some(*id);
        return;
    }
    for item in items.iter().take(12) {
        if let Item::Note(id) = item {
            app.open_notebook_by_id(*id, None);
        }
    }
}

/// Quick Look of the last selected document. A folder shows the first document in it.
pub fn look(ctx: &egui::Context, app: &NoteSysApp, items: &[Item]) {
    let note = items.iter().rev().find_map(|i| match i {
        Item::Note(id) => Some(*id),
        Item::Folder(_) => None,
    });
    let inside = || {
        items.iter().rev().find_map(|i| match i {
            Item::Folder(id) => app
                .library
                .notebooks
                .iter()
                .filter(|n| !n.trashed && n.folder_id == Some(*id))
                .max_by_key(|n| n.modified_at)
                .map(|n| n.id),
            Item::Note(_) => None,
        })
    };
    if let Some(id) = note.or_else(inside) {
        library_finder::toggle_quick_look(ctx, app, id);
    }
}

/// The menu for several things at once. Returns `false`, and shows nothing, if `item` is alone.
pub fn menu(ui: &mut Ui, app: &mut NoteSysApp, item: Item) -> bool {
    let pick = &app.library_ui.pick;
    if pick.selected.len() < 2 || !pick.has(item) {
        return false;
    }
    let items = pick.selected.clone();
    let row = |ui: &mut Ui, icon, label: &str, danger| {
        let hit = widgets::cmd_row_svg(ui, icon, label, danger).clicked();
        if hit {
            ui.close();
        }
        hit
    };
    let places: Vec<_> = items.iter().filter_map(|i| place_of(app, *i)).collect();
    let folders = items
        .iter()
        .filter(|i| matches!(i, Item::Folder(_)))
        .count();
    let notes = items.len() - folders;
    let title = match (folders, notes) {
        (0, n) => crate::i18n::fill("{n} documents", &[&n]),
        (n, 0) => crate::i18n::fill("{n} folders", &[&n]),
        _ => crate::i18n::fill("{} items", &[&items.len()]),
    };
    widgets::menu_title(ui, &title);
    if places.iter().any(|(_, trashed)| *trashed) {
        if row(ui, "undo", crate::i18n::say("Restore"), false) {
            for item in &items {
                set_trashed(app, *item, false);
            }
            app.library_ui.pick.selected.clear();
            app.persist_library();
        }
        return true;
    }
    if notes > 0
        && row(
            ui,
            "notebook",
            &crate::i18n::fill("Open {notes}", &[&notes]),
            false,
        )
    {
        open(app, &items);
    }
    if row(ui, "eye", crate::i18n::say("Quick Look"), false) {
        look(ui.ctx(), app, &items);
    }
    if row(
        ui,
        "folder",
        crate::i18n::say("New Folder with Selection"),
        false,
    ) {
        let parent = places.first().and_then(|(at, _)| *at);
        let ws = app.library.active_workspace.clone();
        let color = app.library_ui.new_folder_color;
        let mut folder = Folder::new(crate::i18n::say("New Folder"), parent);
        folder.color = color;
        folder.workspace = ws;
        let id = folder.id;
        app.library.folders.push(folder);
        put(app, &items, Target::Folder(Some(id)));
        rename(ui.ctx(), app, Item::Folder(id));
    }
    if row(ui, "text-box", crate::i18n::say("Rename\u{2026}"), false) {
        super::organize::rename(app, items.clone());
    }
    if row(ui, "move", crate::i18n::say("Move to\u{2026}"), false) {
        app.library_ui.pick.move_to = Some((items.clone(), None));
    }
    if let Some((Some(at), _)) = places.first()
        && row(ui, "folder", crate::i18n::say("Move Out of Folder"), false)
    {
        let up = app.library.folders.iter().find(|f| f.id == *at);
        let up = up.and_then(|f| f.parent_id);
        put(app, &items, Target::Folder(up));
    }
    if row(ui, "star", crate::i18n::say("Favorite"), false) {
        put(app, &items, Target::Favorites);
    }
    if row(ui, "trash", crate::i18n::say("Move to Trash"), true) {
        trash(ui.ctx(), app, &items);
    }
    true
}

/// "Move to" for several things.
fn move_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some((items, mut to)) = app.library_ui.pick.move_to.take() else {
        return;
    };
    let ws = app.library.active_workspace.clone();
    let mut places: Vec<(Uuid, String)> = app
        .library
        .folders
        .iter()
        .filter(|f| f.workspace == ws && !f.trashed)
        .filter(|f| accepts(app, &items, Target::Folder(Some(f.id))))
        .map(|f| {
            let path = library_finder::folder_display_path(&app.library.folders, f.id);
            (f.id, path)
        })
        .collect();
    places.sort_by_cached_key(|p| p.1.to_lowercase());
    let title = crate::i18n::fill("Move {}", &[&(how_many(app, &items))]);
    let out = widgets::sheet(ctx, "move_items", &title, "Move", 360.0, 420.0, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.selectable_value(&mut to, None, crate::i18n::say("Documents"));
            for (id, path) in &places {
                ui.selectable_value(&mut to, Some(*id), path);
            }
            if places.is_empty() {
                ui.colored_label(
                    text_secondary(),
                    crate::i18n::say("There is no other folder yet."),
                );
            }
        });
    });
    if out.done {
        put(app, &items, Target::Folder(to));
    } else if !out.cancel {
        app.library_ui.pick.move_to = Some((items, to));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(n: usize) -> Vec<Item> {
        (0..n).map(|_| Item::Note(Uuid::new_v4())).collect()
    }

    #[test]
    fn shift_selects_a_range_and_the_arrows_go_on_from_it() {
        let all = notes(6);
        let mut pick = Pick {
            order: all.clone(),
            columns: 3,
            ..Default::default()
        };
        pick.only(all[4]);
        pick.range(all[1]);
        assert_eq!(pick.selected, all[1..=4]);
        pick.only(all[1]);
        pick.step(3, false);
        assert_eq!(pick.selected, [all[4]]);
        pick.step(1, true);
        assert_eq!(pick.selected, [all[4], all[5]]);
        pick.step(9, false);
        assert_eq!(pick.selected, [all[5]]);
        pick.toggle(all[0]);
        pick.toggle(all[5]);
        assert_eq!(pick.selected, [all[0]]);
    }

    #[test]
    fn a_folder_never_goes_into_itself() {
        let top = Folder::new("Top", None);
        let mid = Folder::new("Mid", Some(top.id));
        let low = Folder::new("Low", Some(mid.id));
        let (t, l) = (top.id, low.id);
        let all = [top, mid, low];
        assert!(lies_in(&all, l, t));
        assert!(!lies_in(&all, t, l));
        assert!(lies_in(&all, t, t));
    }
}
