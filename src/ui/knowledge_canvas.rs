//! The Knowledge canvas: an endless board of cards and pages, joined by arrows. Scroll moves it,
//! Ctrl+scroll or a pinch zooms, double-click makes a card, and a card's side dots start an arrow.

use crate::ui::spoken::Tip as _;
use std::cell::RefCell;

use egui::epaint::{CubicBezierShape, Mesh};
use egui::text::LayoutJob;
use egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Id, Key, Margin, Modifiers, Painter,
    PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use rustc_hash::FxHashSet;
use uuid::Uuid;

use super::icons::IconKind;
use super::knowledge_panes::{self as panes, InlineLook, inline_job};
use super::knowledge_standalone::tint_colors;
use super::nsm;
use super::surfaces::{self, Elevation};
use super::theme::*;
use crate::engine::knowledge_inline::parse;
use crate::engine::knowledge_standalone::{CategoryTint, KnowledgeCanvasCard, KnowledgeSpace};
use notesys_design_system::nsm::ButtonSize;

const GRID: f32 = 24.0;
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 3.0;
const MIN_SIZE: Vec2 = Vec2::new(120.0, 48.0);
const PAD: f32 = 12.0;
const MAX_UNDO: usize = 60;

type Edge = (Uuid, Uuid);
type Board = (Vec<KnowledgeCanvasCard>, Vec<Edge>);

#[derive(Default)]
struct State {
    pan: Vec2,
    zoom: f32,
    chosen: FxHashSet<Uuid>,
    chosen_edge: Option<Edge>,
    editing: Option<Uuid>,
    /// The card an arrow is being drawn from.
    linking: Option<Uuid>,
    /// Where a selection box was started, in board units.
    marquee: Option<Pos2>,
    undo: Vec<Board>,
    redo: Vec<Board>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

#[derive(Clone, Copy)]
struct View {
    rect: Rect,
    pan: Vec2,
    zoom: f32,
}

impl View {
    fn to_screen(self, p: Pos2) -> Pos2 {
        self.rect.min + self.pan + p.to_vec2() * self.zoom
    }
    fn to_board(self, p: Pos2) -> Pos2 {
        ((p - self.rect.min - self.pan) / self.zoom).to_pos2()
    }
    fn card(self, c: &KnowledgeCanvasCard) -> Rect {
        Rect::from_min_size(self.to_screen(pos2(c.x, c.y)), vec2(c.w, c.h) * self.zoom)
    }
}

fn bounds(cards: &[KnowledgeCanvasCard]) -> Option<Rect> {
    cards
        .iter()
        .map(|c| Rect::from_min_size(pos2(c.x, c.y), vec2(c.w, c.h)))
        .reduce(Rect::union)
}

/// The pan and zoom that show every card, never larger than life.
fn fitted(cards: &[KnowledgeCanvasCard], size: Vec2) -> (Vec2, f32) {
    let Some(b) = bounds(cards) else {
        return (size * 0.5, 1.0);
    };
    let room = (size - vec2(96.0, 144.0)).max(vec2(80.0, 80.0));
    let zoom = (room.x / b.width().max(1.0))
        .min(room.y / b.height().max(1.0))
        .clamp(MIN_ZOOM, 1.0);
    let middle = vec2(size.x * 0.5, (size.y - 32.0) * 0.5);
    (middle - b.center().to_vec2() * zoom, zoom)
}

/// Keeps the board under the pointer still while the zoom changes.
fn zoomed(pan: Vec2, zoom: f32, by: f32, at: Vec2) -> (Vec2, f32) {
    let new = (zoom * by).clamp(MIN_ZOOM, MAX_ZOOM);
    (at - (at - pan) * (new / zoom), new)
}

/// Where an arrow leaves one card and enters the other: the facing sides' middles.
fn ends(a: Rect, b: Rect) -> [(Pos2, Vec2); 2] {
    let d = b.center() - a.center();
    let across = d.x.abs() * (a.height() + b.height()) > d.y.abs() * (a.width() + b.width());
    if across {
        let s = d.x.signum();
        let x = |r: Rect, s: f32| if s > 0.0 { r.right() } else { r.left() };
        [
            (pos2(x(a, s), a.center().y), vec2(s, 0.0)),
            (pos2(x(b, -s), b.center().y), vec2(-s, 0.0)),
        ]
    } else {
        let s = if d.y < 0.0 { -1.0 } else { 1.0 };
        let y = |r: Rect, s: f32| if s > 0.0 { r.bottom() } else { r.top() };
        [
            (pos2(a.center().x, y(a, s)), vec2(0.0, s)),
            (pos2(b.center().x, y(b, -s)), vec2(0.0, -s)),
        ]
    }
}

fn curve(from: (Pos2, Vec2), to: (Pos2, Vec2)) -> [Pos2; 4] {
    let reach = (from.0.distance(to.0) * 0.4).clamp(16.0, 160.0);
    [from.0, from.0 + from.1 * reach, to.0 + to.1 * reach, to.0]
}

fn paint_arrow(p: &Painter, points: [Pos2; 4], zoom: f32, color: Color32, width: f32) {
    let back = (points[2] - points[3]).normalized();
    let head = (9.0 * zoom).clamp(5.0, 14.0);
    let side = back.rot90() * head * 0.5;
    let tip = points[3];
    let mut line = points;
    line[3] = tip + back * head * 0.7;
    p.add(CubicBezierShape::from_points_stroke(
        line,
        false,
        Color32::TRANSPARENT,
        Stroke::new(width, color),
    ));
    p.add(Shape::convex_polygon(
        vec![tip, tip + back * head + side, tip + back * head - side],
        color,
        Stroke::NONE,
    ));
}

fn distance_to_curve(points: [Pos2; 4], at: Pos2) -> f32 {
    let c = CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::NONE);
    let steps = 20;
    (0..steps)
        .map(|i| {
            let (a, b) = (
                c.sample(i as f32 / steps as f32),
                c.sample((i + 1) as f32 / steps as f32),
            );
            let ab = b - a;
            let t = ((at - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            at.distance(a + ab * t)
        })
        .fold(f32::MAX, f32::min)
}

fn paint_grid(p: &Painter, v: View) {
    let mut step = GRID * v.zoom;
    while step < 14.0 {
        step *= 2.0;
    }
    let color = text_muted().gamma_multiply(0.28);
    let from = vec2(v.pan.x.rem_euclid(step), v.pan.y.rem_euclid(step));
    let mut mesh = Mesh::default();
    let mut y = v.rect.top() + from.y;
    while y < v.rect.bottom() {
        let mut x = v.rect.left() + from.x;
        while x < v.rect.right() {
            mesh.add_colored_rect(Rect::from_center_size(pos2(x, y), vec2(1.5, 1.5)), color);
            x += step;
        }
        y += step;
    }
    p.add(mesh);
}

/// A card's text: its own words, or the start of the page it stands for.
fn words(ks: &KnowledgeSpace, card: &KnowledgeCanvasCard) -> (String, String) {
    match card
        .linked_note_id
        .and_then(|id| ks.notes.iter().find(|n| n.id == id))
    {
        Some(n) => (format!("{}  {}", n.icon, n.title), panes::excerpt(n, 900)),
        None => (card.title.clone(), card.body.clone()),
    }
}

fn body_job(text: &str, look: &InlineLook) -> LayoutJob {
    let mut all = LayoutJob::default();
    // What is written must not move about while one types.
    all.even_rows = false;
    all.wrap.max_width = look.width;
    for (i, line) in text.lines().enumerate() {
        let line = match line.trim_start().strip_prefix("- ") {
            Some(rest) => format!("•  {rest}"),
            None => line.to_owned(),
        };
        if i > 0 {
            all.append("\n", 0.0, egui::TextFormat::default());
        }
        let part = inline_job(&parse(&line), look);
        for s in part.sections {
            let range = s.byte_range.start.0..s.byte_range.end.0;
            all.append(&part.text[range], 0.0, s.format);
        }
    }
    all
}

fn paint_card(ui: &Ui, p: &Painter, ks: &KnowledgeSpace, card: &KnowledgeCanvasCard, v: View) {
    let r = v.card(card);
    let round = (12.0 * v.zoom).clamp(2.0, 16.0);
    let (fill, bar, ink) = tint_colors(card.tint, is_dark());
    p.add(Elevation::Pill.shadow_under(r, round as u8, 1.0));
    p.rect(
        r,
        round,
        fill,
        Stroke::new(1.0_f32, bar.gamma_multiply(0.5)),
        StrokeKind::Inside,
    );
    // Words too small to read are not laid out.
    if v.zoom < 0.22 {
        return;
    }
    let inner = r.shrink(PAD * v.zoom);
    let clip = p.with_clip_rect(p.clip_rect().intersect(r.shrink(2.0)));
    let (title, body) = words(ks, card);
    let look = |size: f32, family: FontFamily, color: Color32| InlineLook {
        size: size * v.zoom,
        family,
        color,
        width: inner.width(),
    };
    let mut y = inner.top();
    if !title.trim().is_empty() {
        let galley = ui.painter().layout_job(inline_job(
            &parse(&title),
            &look(14.0, semibold_family(), ink),
        ));
        clip.galley(pos2(inner.left(), y), galley.clone(), ink);
        y += galley.size().y + 4.0 * v.zoom;
    }
    if !body.trim().is_empty() && y < inner.bottom() {
        let galley = ui.painter().layout_job(body_job(
            &body,
            &look(13.0, FontFamily::Proportional, ink.gamma_multiply(0.88)),
        ));
        clip.galley(pos2(inner.left(), y), galley, ink);
    }
}

fn dots(r: Rect) -> [Pos2; 4] {
    [
        r.center_top(),
        r.right_center(),
        r.center_bottom(),
        r.left_center(),
    ]
}

impl State {
    fn remember(&mut self, ks: &KnowledgeSpace) {
        self.undo
            .push((ks.canvas_cards.clone(), ks.canvas_edges.clone()));
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn step(&mut self, ks: &mut KnowledgeSpace, back: bool) {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some((cards, edges)) = from.pop() {
            to.push((
                std::mem::replace(&mut ks.canvas_cards, cards),
                std::mem::replace(&mut ks.canvas_edges, edges),
            ));
            self.chosen.clear();
            self.chosen_edge = None;
            self.editing = None;
            ks.dirty = true;
        }
    }

    fn delete_chosen(&mut self, ks: &mut KnowledgeSpace) {
        if self.chosen.is_empty() && self.chosen_edge.is_none() {
            return;
        }
        self.remember(ks);
        ks.canvas_cards.retain(|c| !self.chosen.contains(&c.id));
        ks.canvas_edges.retain(|e| {
            Some(*e) != self.chosen_edge
                && !self.chosen.contains(&e.0)
                && !self.chosen.contains(&e.1)
        });
        self.chosen.clear();
        self.chosen_edge = None;
        ks.dirty = true;
    }

    fn duplicate_chosen(&mut self, ks: &mut KnowledgeSpace) {
        if self.chosen.is_empty() {
            return;
        }
        self.remember(ks);
        let copies: Vec<(Uuid, KnowledgeCanvasCard)> = ks
            .canvas_cards
            .iter()
            .filter(|c| self.chosen.contains(&c.id))
            .map(|c| {
                let copy = KnowledgeCanvasCard {
                    id: Uuid::new_v4(),
                    x: c.x + GRID,
                    y: c.y + GRID,
                    ..c.clone()
                };
                (c.id, copy)
            })
            .collect();
        let new = |id: Uuid| copies.iter().find(|(o, _)| *o == id).map(|(_, c)| c.id);
        let edges: Vec<Edge> = ks
            .canvas_edges
            .iter()
            .filter_map(|(a, b)| Some((new(*a)?, new(*b)?)))
            .collect();
        self.chosen = copies.iter().map(|(_, c)| c.id).collect();
        ks.canvas_edges.extend(edges);
        ks.canvas_cards.extend(copies.into_iter().map(|(_, c)| c));
        ks.dirty = true;
    }

    fn add_card(&mut self, ks: &mut KnowledgeSpace, middle: Pos2, page: Option<Uuid>) -> Uuid {
        self.remember(ks);
        let size = if page.is_some() {
            vec2(288.0, 216.0)
        } else {
            vec2(240.0, 120.0)
        };
        let card = KnowledgeCanvasCard {
            id: Uuid::new_v4(),
            title: String::new(),
            body: String::new(),
            x: middle.x - size.x * 0.5,
            y: middle.y - size.y * 0.5,
            w: size.x,
            h: size.y,
            tint: if page.is_some() {
                CategoryTint::Graphite
            } else {
                CategoryTint::Sky
            },
            linked_note_id: page,
        };
        let id = card.id;
        ks.canvas_cards.push(card);
        ks.dirty = true;
        self.chosen = FxHashSet::from_iter([id]);
        self.chosen_edge = None;
        self.editing = page.is_none().then_some(id);
        id
    }

    fn connect(&mut self, ks: &mut KnowledgeSpace, from: Uuid, to: Uuid) {
        if from == to || ks.canvas_edges.contains(&(from, to)) {
            return;
        }
        ks.canvas_edges.push((from, to));
        ks.dirty = true;
    }
}

fn keys(ui: &Ui, st: &mut State, ks: &mut KnowledgeSpace) {
    let ctx = ui.ctx();
    if ctx.memory(|m| m.focused().is_some()) || ks.quick_find_open {
        return;
    }
    let hit = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
    if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
        st.delete_chosen(ks);
    }
    if hit(Modifiers::COMMAND, Key::D) {
        st.duplicate_chosen(ks);
    }
    if hit(Modifiers::COMMAND, Key::A) {
        st.chosen = ks.canvas_cards.iter().map(|c| c.id).collect();
    }
    if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) {
        st.step(ks, false);
    }
    if hit(Modifiers::COMMAND, Key::Z) {
        st.step(ks, true);
    }
    if hit(Modifiers::NONE, Key::Escape) {
        st.chosen.clear();
        st.chosen_edge = None;
    }
    if hit(Modifiers::NONE, Key::Enter) && st.chosen.len() == 1 {
        st.editing = st.chosen.iter().next().copied();
    }
}

fn edit_card(ui: &mut Ui, st: &mut State, ks: &mut KnowledgeSpace, v: View) {
    let Some(id) = st.editing else { return };
    let Some(card) = ks.canvas_cards.iter_mut().find(|c| c.id == id) else {
        st.editing = None;
        return;
    };
    if card.linked_note_id.is_some() {
        st.editing = None;
        return;
    }
    let r = v.card(card);
    let (fill, bar, ink) = tint_colors(card.tint, is_dark());
    let round = (12.0 * v.zoom).clamp(2.0, 16.0);
    ui.painter().rect(
        r,
        round,
        fill,
        Stroke::new(2.0_f32, bar),
        StrokeKind::Outside,
    );
    let inner = r.shrink(PAD * v.zoom);
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    field.set_clip_rect(ui.clip_rect().intersect(r));
    field.spacing_mut().item_spacing.y = 4.0 * v.zoom;
    let (title_id, body_id) = (Id::unique(("kc_title", id)), Id::unique(("kc_body", id)));
    let title = field.add(
        line_edit(&mut card.title)
            .id(title_id)
            .font(FontId::new(14.0 * v.zoom, semibold_family()))
            .text_color(ink)
            .margin(Margin::ZERO)
            .frame(egui::Frame::NONE)
            .hint_text(crate::i18n::say("Title"))
            .desired_width(inner.width()),
    );
    let body = field.add(
        egui::TextEdit::multiline(&mut card.body)
            .id(body_id)
            .font(FontId::proportional(13.0 * v.zoom))
            .text_color(ink)
            .margin(Margin::ZERO)
            .frame(egui::Frame::NONE)
            .hint_text(crate::i18n::say("Write something"))
            .desired_rows(1)
            .desired_width(inner.width()),
    );
    // The card grows with its text.
    let need = (body.rect.bottom() - r.top()) / v.zoom + PAD;
    if need > card.h {
        card.h = need;
    }
    if title.changed() || body.changed() {
        ks.dirty = true;
    }
    let started = Id::unique("kc_edit_started");
    let ctx = ui.ctx();
    if ctx.data(|d| d.get_temp::<Uuid>(started)) != Some(id) {
        ctx.data_mut(|d| d.insert_temp(started, id));
        let to = if card.title.is_empty() || !card.body.is_empty() {
            title_id
        } else {
            body_id
        };
        ctx.memory_mut(|m| m.request_focus(to));
        return;
    }
    if title.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        ctx.memory_mut(|m| m.request_focus(body_id));
        return;
    }
    let left = ui.input(|i| i.key_pressed(Key::Escape))
        || (!ctx.memory(|m| m.has_focus(title_id) || m.has_focus(body_id))
            && ui.input(|i| i.pointer.any_pressed() || i.key_pressed(Key::Tab)));
    if left {
        ctx.data_mut(|d| d.remove::<Uuid>(started));
        st.editing = None;
        // An untouched new card leaves nothing behind.
        if card.title.trim().is_empty() && card.body.trim().is_empty() {
            ks.canvas_cards.retain(|c| c.id != id);
            ks.canvas_edges.retain(|e| e.0 != id && e.1 != id);
            st.chosen.clear();
        }
    }
}

/// The bar of actions above what is selected.
fn selection_bar(ui: &mut Ui, st: &mut State, ks: &mut KnowledgeSpace, v: View) {
    if st.editing.is_some() || st.linking.is_some() || st.marquee.is_some() {
        return;
    }
    if ui.input(|i| i.pointer.is_decidedly_dragging()) {
        return;
    }
    let chosen: Vec<Rect> = ks
        .canvas_cards
        .iter()
        .filter(|c| st.chosen.contains(&c.id))
        .map(|c| v.card(c))
        .collect();
    let Some(around) = chosen.into_iter().reduce(Rect::union) else {
        return;
    };
    let at = pos2(
        around.center().x,
        (around.top() - 12.0).max(v.rect.top() + 56.0),
    );
    let linked = ks
        .canvas_cards
        .iter()
        .find(|c| st.chosen.len() == 1 && st.chosen.contains(&c.id))
        .and_then(|c| c.linked_note_id);
    let mut tint = None;
    let (mut remove, mut copy, mut open, mut edit) = (false, false, false, false);
    egui::Area::new(Id::unique("kc_bar"))
        .order(egui::Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(at)
        .constrain_to(v.rect.shrink(8.0))
        .show(ui.ctx(), |ui| {
            surfaces::frame(ui, 16, Elevation::Popover, Margin::same(8), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for t in CategoryTint::ALL {
                        let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                        let (_, bar, _) = tint_colors(t, is_dark());
                        let k = super::motion::hover_fade(ui.ctx(), resp.id, resp.hovered());
                        ui.painter().circle_filled(r.center(), 7.0 + k, bar);
                        if resp.tip(crate::i18n::say(t.label())).clicked() {
                            tint = Some(t);
                        }
                    }
                    let tool = |ui: &mut Ui, icon, tip: &str| {
                        nsm::icon_button(ui, ("kc_tool", tip), icon, false, ButtonSize::Sm, tip)
                            .clicked()
                    };
                    if linked.is_some() {
                        open = tool(ui, IconKind::Page, crate::i18n::say("Open page"));
                    } else if st.chosen.len() == 1 {
                        edit = tool(ui, IconKind::Pen, crate::i18n::say("Edit (Enter)"));
                    }
                    copy = tool(
                        ui,
                        IconKind::Duplicate,
                        crate::i18n::say("Duplicate (Ctrl+D)"),
                    );
                    remove = tool(ui, IconKind::Trash, crate::i18n::say("Delete (Del)"));
                });
            });
        });
    if let Some(t) = tint {
        st.remember(ks);
        for c in ks
            .canvas_cards
            .iter_mut()
            .filter(|c| st.chosen.contains(&c.id))
        {
            c.tint = t;
        }
        ks.dirty = true;
    }
    if edit {
        st.editing = st.chosen.iter().next().copied();
    }
    if copy {
        st.duplicate_chosen(ks);
    }
    if remove {
        st.delete_chosen(ks);
    }
    if let (true, Some(id)) = (open, linked) {
        panes::open_page(ks, id);
    }
}

/// The bar at the bottom: add things, undo, and the zoom.
fn tool_bar(ui: &mut Ui, st: &mut State, ks: &mut KnowledgeSpace, v: View) {
    let middle = v.to_board(v.rect.center());
    egui::Area::new(Id::unique("kc_tools"))
        .order(egui::Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(v.rect.center().x, v.rect.bottom() - 16.0))
        .show(ui.ctx(), |ui| {
            surfaces::frame(ui, 16, Elevation::Pill, Margin::same(8), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let tool = |ui: &mut Ui, icon, tip: &str| {
                        nsm::icon_button(ui, ("kc_main", tip), icon, false, ButtonSize::Md, tip)
                    };
                    if tool(
                        ui,
                        IconKind::Plus,
                        crate::i18n::say("New card (or double-click the board)"),
                    )
                    .clicked()
                    {
                        st.add_card(ks, middle, None);
                    }
                    let page = tool(ui, IconKind::Page, crate::i18n::say("Add a page"));
                    let mut picked = None;
                    egui::Popup::menu(&page).show(|ui| {
                        ui.set_width(264.0);
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for n in ks.notes.iter().filter(|n| !n.trashed) {
                                    if panes::row(ui, &n.icon, &n.title, false, 0.0).clicked() {
                                        picked = Some(n.id);
                                        ui.close();
                                    }
                                }
                            });
                    });
                    if let Some(id) = picked {
                        st.add_card(ks, middle, Some(id));
                    }
                    ui.add_space(8.0);
                    ui.add_enabled_ui(!st.undo.is_empty(), |ui| {
                        if tool(ui, IconKind::Undo, crate::i18n::say("Undo (Ctrl+Z)")).clicked() {
                            st.step(ks, true);
                        }
                    });
                    ui.add_enabled_ui(!st.redo.is_empty(), |ui| {
                        if tool(ui, IconKind::Redo, crate::i18n::say("Redo (Ctrl+Shift+Z)"))
                            .clicked()
                        {
                            st.step(ks, false);
                        }
                    });
                    ui.add_space(8.0);
                    let mid = v.rect.size() * 0.5;
                    if tool(ui, IconKind::Minus, crate::i18n::say("Zoom out")).clicked() {
                        (st.pan, st.zoom) = zoomed(st.pan, st.zoom, 0.8, mid);
                    }
                    let shown = format!("{:.0}%", st.zoom * 100.0);
                    let label = egui::Label::new(
                        egui::RichText::new(shown)
                            .size(12.0)
                            .family(mono_family())
                            .color(text_secondary()),
                    )
                    .selectable(false)
                    .sense(Sense::click());
                    let resp = ui.add_sized(vec2(48.0, 32.0), label).tip("Show everything");
                    if resp.clicked() {
                        (st.pan, st.zoom) = fitted(&ks.canvas_cards, v.rect.size());
                    }
                    if tool(ui, IconKind::Plus, crate::i18n::say("Zoom in")).clicked() {
                        (st.pan, st.zoom) = zoomed(st.pan, st.zoom, 1.25, mid);
                    }
                });
            });
        });
}

pub fn show(ui: &mut Ui, ks: &mut KnowledgeSpace) {
    let rect = ui.available_rect_before_wrap();
    let base = ui.allocate_rect(rect, Sense::click_and_drag());
    STATE.with(|s| {
        let st = &mut *s.borrow_mut();
        if st.zoom == 0.0 {
            (st.pan, st.zoom) = fitted(&ks.canvas_cards, rect.size());
        }
        board(ui, ks, st, rect, &base);
    });
}

fn board(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State, rect: Rect, base: &egui::Response) {
    keys(ui, st, ks);
    let pointer = ui.ctx().pointer_latest_pos();
    let space = ui.input(|i| i.key_down(Key::Space)) && !ui.memory(|m| m.focused().is_some());
    let over = ui.rect_contains_pointer(rect);
    if over && let Some(p) = pointer {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
        if zoom != 1.0 {
            (st.pan, st.zoom) = zoomed(st.pan, st.zoom, zoom, p - rect.min);
        } else {
            st.pan += scroll;
        }
    }
    let grab = space || ui.input(|i| i.pointer.button_down(PointerButton::Middle));
    if grab && over {
        if ui.input(|i| i.pointer.any_down()) {
            st.pan += ui.input(|i| i.pointer.delta());
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }
    let v = View {
        rect,
        pan: st.pan,
        zoom: st.zoom,
    };
    let p = ui.painter().with_clip_rect(rect);
    paint_grid(&p, v);

    // Arrows, under the cards.
    let screen = |id: Uuid| {
        ks.canvas_cards
            .iter()
            .find(|c| c.id == id)
            .map(|c| v.card(c))
    };
    let on_card = pointer.and_then(|at| {
        ks.canvas_cards
            .iter()
            .rev()
            .find(|c| v.card(c).contains(at))
            .map(|c| c.id)
    });
    let mut near: Option<(f32, Edge)> = None;
    for e in &ks.canvas_edges {
        let (Some(a), Some(b)) = (screen(e.0), screen(e.1)) else {
            continue;
        };
        let [from, to] = ends(a, b);
        let points = curve(from, to);
        if !Rect::from_points(&points).expand(16.0).intersects(rect) {
            continue;
        }
        if let Some(at) = pointer.filter(|_| over && on_card.is_none()) {
            let d = distance_to_curve(points, at);
            if d < 8.0 && near.is_none_or(|n| d < n.0) {
                near = Some((d, *e));
            }
        }
        let lit = st.chosen_edge == Some(*e);
        let color = if lit {
            accent_ink()
        } else {
            text_muted().gamma_multiply(0.9)
        };
        let width = (1.5 * v.zoom).clamp(1.0, 3.0) + if lit { 1.0 } else { 0.0 };
        paint_arrow(&p, points, v.zoom, color, width);
    }
    if near.is_some() && !grab {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    // The board itself.
    if !grab {
        if base.double_clicked_by(PointerButton::Primary)
            && let Some(at) = base.interact_pointer_pos()
        {
            st.add_card(ks, v.to_board(at), None);
            return;
        }
        if base.clicked() {
            st.chosen.clear();
            st.chosen_edge = near.map(|n| n.1);
        }
        if base.drag_started_by(PointerButton::Primary) {
            st.marquee = ui
                .input(|i| i.pointer.press_origin())
                .map(|p| v.to_board(p));
        }
    }

    // Cards.
    let mut moved: Option<Vec2> = None;
    let mut open = None;
    let order: Vec<Uuid> = ks.canvas_cards.iter().map(|c| c.id).collect();
    for id in order {
        let Some(i) = ks.canvas_cards.iter().position(|c| c.id == id) else {
            continue;
        };
        let r = v.card(&ks.canvas_cards[i]);
        if !r.expand(24.0).intersects(rect) {
            continue;
        }
        if st.editing == Some(id) {
            continue;
        }
        let card_id = Id::unique(("kc_card", id));
        let resp = ui.interact(r.intersect(rect), card_id, Sense::click_and_drag());
        let chosen = st.chosen.contains(&id);
        paint_card(ui, &p, ks, &ks.canvas_cards[i], v);
        let round = (12.0 * v.zoom).clamp(2.0, 16.0);
        if chosen {
            let line = Stroke::new(2.0_f32, accent_color());
            p.rect_stroke(r, round, line, StrokeKind::Outside);
        }
        if grab {
            continue;
        }
        if resp.drag_started_by(PointerButton::Primary) {
            if !chosen {
                st.chosen = FxHashSet::from_iter([id]);
            }
            st.chosen_edge = None;
            st.remember(ks);
        }
        if resp.dragged_by(PointerButton::Primary) {
            moved = Some(resp.drag_delta() / v.zoom);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if resp.double_clicked() {
            match ks.canvas_cards[i].linked_note_id {
                Some(page) => open = Some(page),
                None => {
                    st.remember(ks);
                    st.editing = Some(id);
                }
            }
        } else if resp.clicked() {
            st.chosen_edge = None;
            if ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                if !st.chosen.remove(&id) {
                    st.chosen.insert(id);
                }
            } else {
                st.chosen = FxHashSet::from_iter([id]);
            }
        }
        // Size, from the lower right corner.
        let corner = Rect::from_center_size(r.right_bottom() - vec2(6.0, 6.0), vec2(20.0, 20.0));
        let grip = ui.interact(corner, card_id.with("size"), Sense::drag());
        if grip.hovered() || grip.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
        }
        if grip.drag_started() {
            st.remember(ks);
        }
        if grip.dragged() {
            let c = &mut ks.canvas_cards[i];
            c.w = (c.w + grip.drag_delta().x / v.zoom).max(MIN_SIZE.x);
            c.h = (c.h + grip.drag_delta().y / v.zoom).max(MIN_SIZE.y);
            ks.dirty = true;
        }
        // Side dots, from which an arrow is drawn.
        let close = pointer.is_some_and(|at| r.expand(16.0).contains(at));
        let show = super::motion::hover_fade(
            ui.ctx(),
            card_id.with("dots"),
            close && over && v.zoom > 0.3 && st.marquee.is_none() && !resp.dragged(),
        );
        if show > 0.01 && st.linking.is_none_or(|l| l == id) {
            for (n, at) in dots(r).into_iter().enumerate() {
                let hot = ui.interact(
                    Rect::from_center_size(at, vec2(20.0, 20.0)),
                    card_id.with(("dot", n)),
                    Sense::drag(),
                );
                let size = 4.0 + if hot.hovered() { 2.0 } else { 0.0 };
                p.circle(
                    at,
                    size,
                    accent_color().gamma_multiply(show),
                    Stroke::new(2.0_f32, card_fill().gamma_multiply(show)),
                );
                if hot.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                }
                if hot.drag_started() {
                    st.linking = Some(id);
                }
            }
        }
    }
    if let Some(d) = moved.filter(|d| *d != Vec2::ZERO) {
        for c in ks
            .canvas_cards
            .iter_mut()
            .filter(|c| st.chosen.contains(&c.id))
        {
            c.x += d.x;
            c.y += d.y;
        }
        ks.dirty = true;
    }

    // An arrow on its way.
    if let (Some(from), Some(at)) = (st.linking, pointer) {
        let target = on_card.filter(|t| *t != from);
        if let Some(a) = ks
            .canvas_cards
            .iter()
            .find(|c| c.id == from)
            .map(|c| v.card(c))
        {
            let b = target
                .and_then(|t| ks.canvas_cards.iter().find(|c| c.id == t))
                .map_or(Rect::from_center_size(at, Vec2::ZERO), |c| v.card(c));
            let [start, end] = ends(a, b);
            paint_arrow(&p, curve(start, end), v.zoom, accent_color(), 2.0);
            if target.is_some() {
                let line = Stroke::new(2.0_f32, accent_color());
                p.rect_stroke(b, 12.0 * v.zoom, line, StrokeKind::Outside);
            }
        }
        if ui.input(|i| i.pointer.any_released()) {
            st.linking = None;
            match target {
                Some(to) => {
                    st.remember(ks);
                    st.connect(ks, from, to);
                }
                // Let go over the empty board: a new card at the arrow's end.
                None if on_card.is_none() && rect.contains(at) => {
                    let new = st.add_card(ks, v.to_board(at), None);
                    st.connect(ks, from, new);
                }
                None => {}
            }
        }
    }

    if let (Some(from), Some(at)) = (st.marquee, pointer) {
        let area = Rect::from_two_pos(v.to_screen(from), at);
        p.rect(
            area,
            4.0,
            accent_color().gamma_multiply(0.10),
            Stroke::new(1.0_f32, accent_color().gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
        st.chosen = ks
            .canvas_cards
            .iter()
            .filter(|c| v.card(c).intersects(area))
            .map(|c| c.id)
            .collect();
        if !ui.input(|i| i.pointer.any_down()) {
            st.marquee = None;
        }
    }

    edit_card(ui, st, ks, v);
    if ks.canvas_cards.is_empty() {
        let at = rect.center() - vec2(0.0, 16.0);
        p.text(
            at,
            Align2::CENTER_CENTER,
            crate::i18n::say("Double-click anywhere to write a card"),
            FontId::proportional(15.0),
            text_secondary(),
        );
        p.text(
            at + vec2(0.0, 24.0),
            Align2::CENTER_CENTER,
            crate::i18n::say("Drag from a card’s side to connect it"),
            FontId::proportional(13.0),
            text_muted(),
        );
    }
    selection_bar(ui, st, ks, v);
    tool_bar(ui, st, ks, v);
    if let Some(page) = open {
        panes::open_page(ks, page);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(x: f32, y: f32) -> KnowledgeCanvasCard {
        KnowledgeCanvasCard {
            id: Uuid::new_v4(),
            x,
            y,
            w: 100.0,
            h: 50.0,
            ..Default::default()
        }
    }

    #[test]
    fn everything_fits_and_zooming_keeps_the_point_under_the_pointer() {
        let cards = [card(-900.0, 0.0), card(2000.0, 1500.0)];
        let size = vec2(1000.0, 700.0);
        let (pan, zoom) = fitted(&cards, size);
        let v = View {
            rect: Rect::from_min_size(pos2(40.0, 60.0), size),
            pan,
            zoom,
        };
        assert!(cards.iter().all(|c| v.rect.contains_rect(v.card(c))));
        let at = vec2(300.0, 200.0);
        let before = v.to_board(v.rect.min + at);
        let (pan, zoom) = zoomed(pan, zoom, 1.7, at);
        let after = View { pan, zoom, ..v }.to_board(v.rect.min + at);
        assert!(before.distance(after) < 0.01);
        assert_eq!(zoomed(pan, zoom, 1e9, at).1, MAX_ZOOM);
    }

    #[test]
    fn arrows_leave_from_the_facing_sides() {
        let a = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let right = ends(a, a.translate(vec2(300.0, 20.0)));
        assert_eq!((right[0].0.x, right[1].0.x), (100.0, 300.0));
        let above = ends(a, a.translate(vec2(10.0, -300.0)));
        assert_eq!((above[0].0.y, above[1].0.y), (0.0, -250.0));
    }

    #[test]
    fn copies_keep_their_arrows_and_undo_brings_everything_back() {
        let mut ks = KnowledgeSpace::empty();
        ks.canvas_cards = vec![card(0.0, 0.0), card(300.0, 0.0), card(0.0, 300.0)];
        let ids: Vec<Uuid> = ks.canvas_cards.iter().map(|c| c.id).collect();
        ks.canvas_edges = vec![(ids[0], ids[1]), (ids[1], ids[2])];
        let mut st = State {
            chosen: FxHashSet::from_iter([ids[0], ids[1]]),
            ..Default::default()
        };
        st.duplicate_chosen(&mut ks);
        assert_eq!((ks.canvas_cards.len(), ks.canvas_edges.len()), (5, 3));
        st.chosen = FxHashSet::from_iter([ids[1]]);
        st.delete_chosen(&mut ks);
        assert_eq!((ks.canvas_cards.len(), ks.canvas_edges.len()), (4, 1));
        st.step(&mut ks, true);
        assert_eq!((ks.canvas_cards.len(), ks.canvas_edges.len()), (5, 3));
        st.step(&mut ks, true);
        assert_eq!((ks.canvas_cards.len(), ks.canvas_edges.len()), (3, 2));
        st.step(&mut ks, false);
        assert_eq!(ks.canvas_cards.len(), 5);
    }
}
