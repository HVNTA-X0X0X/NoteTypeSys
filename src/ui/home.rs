//! The home screen: tiles that can be moved and resized. Each one shows a little of the app as it
//! is right now and opens the rest with a click.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Painter, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use uuid::Uuid;

use super::icons::{IconKind, paint_icon};
use super::knowledge_db::NewBase;
use super::nsm::{self, ButtonVariant};
use super::theme::*;
use super::widgets::{cmd_row, menu_divider};
use super::{calendar, motion, surfaces};
use crate::engine::calendar::{day_key, week_start};
use crate::engine::knowledge_standalone::{
    HomeTile, HomeWidget, KnowledgeSection, KnowledgeSpace, NotionBlockKind, NotionTemplate, Wants,
};

const GAP: f32 = 14.0;
const PAD: f32 = 14.0;
const ROUND: u8 = 20;
const ROW_H: f32 = 118.0;
const MOST_ROWS: u8 = 4;
/// Horizontal inset of row hover pills (`PAD - 6.0` expansion) inside a tile.
const LINE_INSET: u8 = (PAD as u8).saturating_sub(6);
const ROW_ROUND: CornerRadius = concentric_radius(ROUND, LINE_INSET);
const BADGE_ROUND: CornerRadius = concentric_radius(ROW_ROUND.nw, 4);

fn tile_glass() -> bool {
    super::floating::on() && effective_surface_bg(crate::appearance::card_bg()).is_none()
}

/// What a click on the home screen asks for.
#[derive(Default)]
pub struct Asked {
    pub page: Option<Uuid>,
    pub database: Option<Uuid>,
    pub new_database: Option<NewBase>,
    pub template: Option<NotionTemplate>,
    day: Option<NaiveDate>,
    pub dirty: bool,
}

/// A tile that is being moved or resized.
#[derive(Clone, Copy)]
struct Held {
    kind: HomeWidget,
    resize: bool,
    /// Where the pointer took hold: from the corner of the tile, or from its bottom right.
    grip: Vec2,
}

fn title(kind: HomeWidget) -> (&'static str, IconKind) {
    match kind {
        HomeWidget::Today => (crate::i18n::say("Today"), IconKind::Clock),
        HomeWidget::Cards => (crate::i18n::say("Cards due"), IconKind::Flashcards),
        HomeWidget::Month => (crate::i18n::say("Month"), IconKind::Calendar),
        HomeWidget::Tasks => (crate::i18n::say("To-dos"), IconKind::CheckList),
        HomeWidget::Recent => (crate::i18n::say("Recent notes"), IconKind::Page),
        HomeWidget::Databases => (crate::i18n::say("Databases"), IconKind::DatabaseGrid),
        HomeWidget::Templates => (
            crate::i18n::say("Start from a template"),
            IconKind::Sparkles,
        ),
        HomeWidget::Habits => (crate::i18n::say("Habits"), IconKind::Flame),
    }
}

/// Puts each tile into the first gap it fits, line by line. Returns column and row of each.
fn pack(tiles: &[HomeTile], cols: usize) -> Vec<(usize, usize)> {
    let mut full: Vec<bool> = Vec::new();
    let mut out = Vec::with_capacity(tiles.len());
    for t in tiles {
        let (w, h) = (usize::from(t.w).clamp(1, cols), usize::from(t.h).max(1));
        let mut at = 0;
        loop {
            let (x, y) = (at % cols, at / cols);
            if full.len() < (y + h) * cols {
                full.resize((y + h) * cols, false);
            }
            let cells = (y..y + h).flat_map(|r| (x..x + w).map(move |c| r * cols + c));
            if x + w <= cols && cells.clone().all(|c| !full[c]) {
                cells.for_each(|c| full[c] = true);
                out.push((x, y));
                break;
            }
            at += 1;
        }
    }
    out
}

struct Grid {
    cols: usize,
    cell: Vec2,
}

impl Grid {
    fn new(width: f32) -> Self {
        let cols = (((width + GAP) / (150.0 + GAP)) as usize).clamp(2, 6);
        let cell = vec2((width - GAP * (cols - 1) as f32) / cols as f32, ROW_H);
        Self { cols, cell }
    }

    fn size(&self, t: &HomeTile) -> Vec2 {
        let side = |n: usize, one: f32| n as f32 * (one + GAP) - GAP;
        let w = usize::from(t.w).min(self.cols);
        vec2(side(w, self.cell.x), side(usize::from(t.h), self.cell.y))
    }

    fn at(&self, (x, y): (usize, usize)) -> Vec2 {
        vec2(
            x as f32 * (self.cell.x + GAP),
            y as f32 * (self.cell.y + GAP),
        )
    }

    /// The tile size nearest to `size`.
    fn snapped(&self, kind: HomeWidget, size: Vec2) -> (u8, u8) {
        let n = |len: f32, one: f32| ((len + GAP) / (one + GAP)).round().max(1.0) as u8;
        let (w, h) = kind.least();
        (
            n(size.x, self.cell.x).max(w).min(self.cols as u8),
            n(size.y, self.cell.y).clamp(h, MOST_ROWS),
        )
    }
}

/// Moves tile `i` to where it comes to lie nearest to `want`.
fn moved(tiles: &[HomeTile], i: usize, want: Vec2, grid: &Grid) -> Vec<HomeTile> {
    let mut best = tiles.to_vec();
    let mut far = f32::MAX;
    for to in 0..tiles.len() {
        let mut order = tiles.to_vec();
        let tile = order.remove(i);
        order.insert(to, tile);
        let off = (grid.at(pack(&order, grid.cols)[to]) - want).length();
        // The place it has already wins if another is as good.
        let off = if to == i { off - 1.0 } else { off };
        if off < far {
            (best, far) = (order, off);
        }
    }
    best
}

pub fn tiles(ui: &mut Ui, ks: &mut KnowledgeSpace, today: NaiveDate) -> Asked {
    let mut asked = Asked::default();
    let grid = Grid::new(ui.available_width());
    let state = Id::unique("home_tile_held");
    let mut held: Option<Held> = ui.data(|d| d.get_temp(state)).flatten();
    if held.is_some_and(|h| !ks.home.iter().any(|t| t.kind == h.kind)) {
        held = None;
    }
    let origin = ui.cursor().min;
    let pointer = ui.input(|i| i.pointer.interact_pos());

    // What the tiles look like while one of them is held.
    let mut tiles = ks.home.clone();
    let mut in_hand = None;
    if let (Some(h), Some(p)) = (held, pointer)
        && let Some(i) = tiles.iter().position(|t| t.kind == h.kind)
    {
        if h.resize {
            let corner = origin + grid.at(pack(&tiles, grid.cols)[i]);
            let least = tiles[i].kind.least();
            let least = grid.size(&HomeTile {
                kind: h.kind,
                w: least.0,
                h: least.1,
            });
            let size = (p + h.grip - corner).max(least * 0.92);
            let size = size.min(vec2(
                grid.size(&HomeTile { w: 6, ..tiles[i] }).x,
                4.2 * (ROW_H + GAP),
            ));
            (tiles[i].w, tiles[i].h) = grid.snapped(h.kind, size);
            in_hand = Some(Rect::from_min_size(corner, size));
        } else {
            let at = p - h.grip;
            tiles = moved(&tiles, i, at - origin, &grid);
            in_hand = Some(Rect::from_min_size(at, grid.size(&ks.home[i])));
        }
    }
    if held.is_some() {
        ui.ctx().set_cursor_icon(match held {
            Some(h) if h.resize => CursorIcon::ResizeNwSe,
            _ => CursorIcon::Grabbing,
        });
        if ui.input(|i| i.pointer.any_released() || !i.pointer.any_down()) {
            held = None;
            asked.dirty |= ks.home != tiles;
            ks.home.clone_from(&tiles);
        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
            held = None;
        }
    }

    let places = pack(&tiles, grid.cols);
    let rows = places
        .iter()
        .zip(&tiles)
        .map(|(p, t)| p.1 + usize::from(t.h))
        .max()
        .unwrap_or(0);
    let high = (rows as f32 * (ROW_H + GAP) - GAP).max(0.0);
    ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());

    let mut change = None;
    // The one in the hand is on top, so it comes last.
    let mut order: Vec<usize> = (0..tiles.len()).collect();
    order.sort_by_key(|&i| held.is_some_and(|h| h.kind == tiles[i].kind));
    for i in order {
        let t = tiles[i];
        let id = Id::unique(("home_tile", t.kind));
        let mine = held.filter(|h| h.kind == t.kind);
        let rest = Rect::from_min_size(origin + grid.at(places[i]), grid.size(&t));
        let goal = in_hand.filter(|_| mine.is_some()).unwrap_or(rest);
        // Relative to the grid, so that scrolling moves the tiles at once.
        let quick = if mine.is_some() { 0.06 } else { 0.36 };
        let glide =
            |name: &str, to: f32| motion::spring_to(ui.ctx(), id.with(name), to, quick, 0.84);
        let corner = vec2(
            glide("x", goal.left() - origin.x),
            glide("y", goal.top() - origin.y),
        );
        let size = vec2(glide("w", goal.width()), glide("h", goal.height()));
        let rect = Rect::from_min_size(origin + corner, size.max(Vec2::splat(40.0)));
        let up = motion::spring_to(
            ui.ctx(),
            id.with("up"),
            f32::from(mine.is_some()),
            0.24,
            0.9,
        );
        if mine.is_some() {
            // Where it goes when it is let go.
            let slot = if tile_glass() {
                selected_on_glass()
            } else {
                fill_soft()
            };
            ui.painter().rect_filled(rest, ROUND, slot);
        }
        if !ui.is_rect_visible(rect.expand(24.0)) {
            continue;
        }
        let tools = held.is_none() || mine.is_some();
        let took = tile(
            ui,
            ks,
            t,
            id,
            rect,
            up,
            tools,
            today,
            &grid,
            &mut asked,
            &mut change,
        );
        held = held.or(took);
    }
    if let Some((kind, size)) = change {
        match size {
            Some((w, h)) => {
                if let Some(t) = ks.home.iter_mut().find(|t| t.kind == kind) {
                    (t.w, t.h) = (w, h);
                }
            }
            None => ks.home.retain(|t| t.kind != kind),
        }
        asked.dirty = true;
    }
    ui.data_mut(|d| d.insert_temp(state, held));

    let missing: Vec<_> = HomeWidget::ALL
        .into_iter()
        .filter(|k| !ks.home.iter().any(|t| t.kind == *k))
        .collect();
    if !missing.is_empty() {
        ui.add_space(GAP);
        ui.vertical_centered(|ui| {
            let icon = Some(IconKind::Plus);
            let add = nsm::button(
                ui,
                "home_add",
                icon,
                crate::i18n::say("Add a tile"),
                ButtonVariant::Ghost,
                28.0,
            );
            egui::Popup::menu(&add).show(|ui| {
                crate::ui::widgets::fit_menu(ui);
                for kind in missing {
                    let (name, icon) = title(kind);
                    if cmd_row(ui, icon, name, false).clicked() {
                        ks.home.push(kind.tile());
                        asked.dirty = true;
                        ui.close();
                    }
                }
            });
        });
    }
    if let Some(day) = asked.day {
        ks.calendar_anchor_date = day_key(day);
        ks.calendar_selected_day = Some(day_key(day));
        ks.active_section = KnowledgeSection::Calendar;
    }
    asked
}

type Change = Option<(HomeWidget, Option<(u8, u8)>)>;

#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    t: HomeTile,
    id: Id,
    rect: Rect,
    up: f32,
    tools: bool,
    today: NaiveDate,
    grid: &Grid,
    asked: &mut Asked,
    change: &mut Change,
) -> Option<Held> {
    let mut took = None;
    let (name, icon) = title(t.kind);
    let body = ui.interact(rect, id, Sense::click_and_drag());
    let round = CornerRadius::same(ROUND);
    let p = ui.painter().clone();
    let lift = up
        + (1.0 - up)
            * 0.35
            * motion::hover_fade(ui.ctx(), id.with("over"), body.contains_pointer());
    let glass = tile_glass();
    if lift > 0.01 && (!glass || up > 0.01) {
        let blur = 10.0 + 22.0 * up;
        let below = rect.translate(vec2(0.0, 2.0 + 10.0 * up));
        let color = surfaces::SHADOW.gamma_multiply(lift);
        p.add(egui::epaint::RectShape::filled(below, round, color).with_blur_width(blur));
    }
    if glass {
        surfaces::paint(
            &p,
            rect,
            f32::from(ROUND),
            is_dark(),
            surfaces::Elevation::Pill,
        );
    } else {
        let line = Stroke::new(1.0_f32, border_subtle());
        p.rect(rect, round, card_fill(), line, StrokeKind::Inside);
    }
    if body.drag_started()
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        took = Some(Held {
            kind: t.kind,
            resize: false,
            grip: at - rect.min,
        });
    }
    body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, name));

    // Name of the tile, and what can be done with it.
    let head = Rect::from_min_size(
        rect.min + Vec2::splat(PAD),
        vec2(rect.width() - 2.0 * PAD, 16.0),
    );
    let sign = Rect::from_min_size(head.min, Vec2::splat(15.0));
    paint_icon(&p, sign, icon, accent_ink());
    let words = Rect::from_min_max(
        pos2(sign.right() + 7.0, head.top()),
        head.max - vec2(24.0, 0.0),
    );
    let font = FontId::new(12.5, semibold_family());
    clipped(&p, words, name, font, text_secondary());

    let inside = Rect::from_min_max(
        pos2(rect.left() + PAD, head.bottom() + 8.0),
        rect.max - vec2(PAD, PAD),
    );
    if inside.width() > 30.0 && inside.height() > 16.0 {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id.with("in"))
                .max_rect(inside)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(inside.expand(2.0).intersect(ui.clip_rect()));
        let ui = &mut child;
        let mut body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            match t.kind {
                HomeWidget::Today => agenda(ui, ks, today, asked),
                HomeWidget::Cards => cards(ui, ks),
                HomeWidget::Month => month(ui, ks, today, asked),
                HomeWidget::Tasks => tasks(ui, ks, today, asked),
                HomeWidget::Recent => recent(ui, ks, asked),
                HomeWidget::Databases => databases(ui, ks, asked),
                HomeWidget::Templates => templates(ui, asked),
                HomeWidget::Habits => super::habits::tile(ui, ks, today),
            }
        };
        if glass {
            on_glass(ui, body);
        } else {
            body(ui);
        }
    }

    let over = tools && ui.rect_contains_pointer(rect.expand(6.0));
    let shown = motion::hover_fade(ui.ctx(), id.with("tools"), over);
    let more = Rect::from_center_size(pos2(head.right() - 6.0, head.center().y), Vec2::splat(24.0));
    let dots = ui.interact(more, id.with("more"), Sense::click());
    if dots.hovered() {
        let fill = if glass {
            selected_on_glass()
        } else {
            fill_control()
        };
        p.rect_filled(more, ROW_ROUND, fill);
    }
    paint_icon(
        &p,
        more.shrink(5.0),
        IconKind::MoreDots,
        text_secondary().gamma_multiply(shown),
    );
    dots.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            crate::i18n::fill("{name}: size", &[&name]),
        )
    });
    let menu = |ui: &mut Ui| {
        ui.set_width(196.0);
        let (w, h) = t.kind.least();
        let sizes = [
            (crate::i18n::say("Small"), 1, 1),
            (crate::i18n::say("Wide"), 2, 1),
            (crate::i18n::say("Medium"), 2, 2),
            (crate::i18n::say("Tall"), 2, 3),
            (crate::i18n::say("Large"), 4, 2),
        ];
        for (label, sw, sh) in sizes {
            if sw < w || sh < h || usize::from(sw) > grid.cols {
                continue;
            }
            let icon = if (t.w, t.h) == (sw, sh) {
                IconKind::Check
            } else {
                IconKind::Grid
            };
            if cmd_row(ui, icon, label, false).clicked() {
                *change = Some((t.kind, Some((sw, sh))));
                ui.close();
            }
        }
        menu_divider(ui);
        if cmd_row(ui, IconKind::Trash, "Remove the tile", true).clicked() {
            *change = Some((t.kind, None));
            ui.close();
        }
    };
    egui::Popup::menu(&dots).show(menu);

    // The corner to resize with, a short arc along the edge.
    let grip = Rect::from_min_max(rect.max - Vec2::splat(22.0), rect.max + Vec2::splat(4.0));
    let corner = ui
        .interact(grip, id.with("size"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeNwSe);
    corner.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            crate::i18n::fill("Resize {name}", &[&name]),
        )
    });
    if shown > 0.01 {
        let middle = rect.max - Vec2::splat(f32::from(ROUND));
        let r = f32::from(ROUND) - 4.0;
        let arc = (0..=10).map(|i| {
            let a = (8.0 + 7.4 * i as f32).to_radians();
            middle + r * Vec2::angled(a)
        });
        let color = if corner.hovered() || up > 0.5 {
            accent_ink()
        } else {
            text_muted()
        };
        let pen = egui::epaint::PathStroke::new(3.0, color.gamma_multiply(shown));
        p.add(egui::Shape::line(arc.collect(), pen));
    }
    if corner.drag_started()
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        took = Some(Held {
            kind: t.kind,
            resize: true,
            grip: rect.max - at,
        });
    }
    took
}

/// One line that ends in "…" when there is no room for it. Returns how wide it is.
fn clipped(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(0.0));
    let g = p.ctx().fonts_mut(|f| f.layout_job(job));
    let w = g.size().x;
    p.galley(pos2(r.left(), r.center().y - g.size().y * 0.5), g, color);
    w
}

/// A line of a list with something at its right end.
fn line(ui: &mut Ui, high: f32, label: &str, paint: impl FnOnce(&Painter, Rect)) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
    if ui.is_rect_visible(rect) {
        let over = motion::hover_fade(ui.ctx(), resp.id, resp.hovered());
        let back = rect.expand2(vec2(6.0, 0.0));
        let p = ui
            .painter()
            .with_clip_rect(ui.clip_rect().expand2(vec2(6.0, 0.0)));
        p.rect_filled(back, ROW_ROUND, fill_soft().gamma_multiply(over));
        paint(ui.painter(), rect);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(text_muted()));
}

fn agenda(ui: &mut Ui, ks: &KnowledgeSpace, today: NaiveDate, asked: &mut Asked) {
    const LINE: f32 = 22.0;
    let days = calendar::entries(ks, today, today + Duration::days(7));
    let now = days.iter().find(|d| d.0 == today).map_or(&[][..], |d| &d.1);
    let head = ui.available_rect_before_wrap();
    let big = head.height() > 110.0;
    if big {
        let (r, resp) = ui.allocate_exact_size(vec2(head.width(), 34.0), Sense::click());
        let font = FontId::new(30.0, display_family());
        let day = today.day().to_string();
        let w = clipped(ui.painter(), r, &day, font, text_primary());
        let name = Rect::from_min_max(pos2(r.left() + w + 9.0, r.top() + 5.0), r.max);
        let font = FontId::new(13.0, semibold_family());
        clipped(ui.painter(), name, &today.said("%A"), font, accent_color());
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            asked.day = Some(today);
        }
        ui.add_space(4.0);
    }
    if now.is_empty() {
        quiet(ui, crate::i18n::say("Nothing on today"));
    }
    let mut left = ((ui.available_height() + 2.0) / (LINE + 2.0)) as usize;
    let mut show = |ui: &mut Ui, day: NaiveDate, list: &[calendar::Entry], left: &mut usize| {
        // What is still to come is worth more room than what is over.
        let over = list.iter().filter(|e| e.past).count();
        let skip = over.min(list.len().saturating_sub(*left));
        let rest = &list[skip..];
        let fits = if rest.len() > *left {
            left.saturating_sub(1)
        } else {
            rest.len()
        };
        for e in &rest[..fits] {
            let fade = if e.past { 0.5 } else { 1.0 };
            let hit = line(ui, LINE, &e.title, |p, r| {
                let bar = Rect::from_min_size(r.min + vec2(0.0, 3.0), vec2(3.0, r.height() - 6.0));
                p.rect_filled(bar, 1.5, e.color.gamma_multiply(fade));
                let small = FontId::proportional(11.0);
                let muted = text_muted().gamma_multiply(fade);
                let time = p.layout_no_wrap(e.time.clone(), small, muted);
                let edge = r.right() - time.size().x;
                p.galley(pos2(edge, r.center().y - time.size().y * 0.5), time, muted);
                let words =
                    Rect::from_min_max(pos2(r.left() + 9.0, r.top()), pos2(edge - 6.0, r.bottom()));
                clipped(
                    p,
                    words,
                    &e.title,
                    FontId::proportional(12.5),
                    text_primary().gamma_multiply(fade),
                );
            });
            if hit.clicked() {
                asked.day = Some(day);
            }
        }
        *left = left.saturating_sub(fits);
        if fits < rest.len() && *left > 0 {
            let more = crate::i18n::fill("{} more", &[&(rest.len() - fits)]);
            if line(ui, LINE, &more, |p, r| {
                clipped(p, r, &more, FontId::proportional(11.5), text_muted());
            })
            .clicked()
            {
                asked.day = Some(day);
            }
            *left -= 1;
        }
    };
    if now.is_empty() {
        left = left.saturating_sub(1);
    }
    show(ui, today, now, &mut left);
    for (day, list) in days.iter().filter(|d| d.0 != today) {
        if left < 2 {
            break;
        }
        let name = if *day == today + Duration::days(1) {
            crate::i18n::say("Tomorrow").to_owned()
        } else {
            day.said("%A")
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::hover());
        let r = r.translate(vec2(0.0, 3.0));
        clipped(
            ui.painter(),
            r,
            &name,
            FontId::new(11.5, semibold_family()),
            text_secondary(),
        );
        left -= 1;
        show(ui, *day, list, &mut left);
    }
}

fn cards(ui: &mut Ui, ks: &mut KnowledgeSpace) {
    let n = ks.cards_due;
    let all = ui.available_rect_before_wrap();
    let wide = all.width() > 210.0;
    let left = if wide { all.width() * 0.5 } else { all.width() };
    let number = Rect::from_min_size(all.min - vec2(0.0, 4.0), vec2(left, 36.0));
    let font = FontId::new(32.0, display_family());
    let used = clipped(ui.painter(), number, &n.to_string(), font, text_primary());
    let streak = ks.home_feed.streak;
    let say = match (n, streak) {
        (0, 0) => crate::i18n::say("Nothing to review").to_owned(),
        (0, _) => crate::i18n::fill("All done · {streak} in a row", &[&streak]),
        (_, 0 | 1) => crate::i18n::say("ready to review").to_owned(),
        _ => crate::i18n::fill("ready · {streak} days in a row", &[&streak]),
    };
    let under = Rect::from_min_size(number.left_bottom(), vec2(left, 16.0));
    clipped(
        ui.painter(),
        under,
        &say,
        FontId::proportional(12.0),
        text_muted(),
    );
    if n > 0 {
        // Below if there is room, or next to the number.
        let corner = if all.height() > 90.0 {
            pos2(all.left(), under.bottom() + 10.0)
        } else {
            pos2(all.left() + used + 12.0, number.center().y - 13.0)
        };
        let place = Rect::from_min_size(corner, vec2(left, 26.0));
        let mut below = ui.new_child(egui::UiBuilder::new().id_salt("review").max_rect(place));
        if nsm::button(
            &mut below,
            "home_review",
            None,
            crate::i18n::say("Review"),
            ButtonVariant::Primary,
            26.0,
        )
        .clicked()
        {
            ks.wants = Some(Wants::Review);
        }
    }
    if wide && ks.home_feed.ahead.iter().any(|n| *n > 0) {
        // The week ahead.
        let area = Rect::from_min_max(pos2(all.left() + left + 10.0, all.top() - 8.0), all.max);
        let most = ks.home_feed.ahead.iter().copied().max().unwrap_or(0).max(1) as f32;
        let step = area.width() / 7.0;
        let base = area.bottom() - 16.0;
        let day = chrono::Local::now().date_naive();
        for (i, n) in ks.home_feed.ahead.iter().enumerate() {
            let x = area.left() + step * (i as f32 + 0.5);
            let high = ((base - area.top()).max(8.0) * *n as f32 / most).max(3.0);
            let bar = Rect::from_min_max(pos2(x - 5.0, base - high), pos2(x + 5.0, base));
            let color = if i == 0 {
                accent_color()
            } else {
                accent_color().gamma_multiply(0.45)
            };
            let color = if *n == 0 { fill_control() } else { color };
            ui.painter().rect_filled(bar, 3, color);
            let name = crate::i18n::day_letter(day + Duration::days(i as i64));
            let font = FontId::proportional(10.0);
            let at = pos2(x, area.bottom() - 5.0);
            ui.painter()
                .text(at, Align2::CENTER_CENTER, name, font, text_muted());
        }
        let resp = ui.interact(area, ui.scope_id().with("ahead"), Sense::hover());
        resp.tip("Cards that come up in the next seven days");
    }
}

fn month(ui: &mut Ui, ks: &KnowledgeSpace, today: NaiveDate, asked: &mut Asked) {
    let all = ui.available_rect_before_wrap();
    let first = today.with_day(1).unwrap_or(today);
    let monday = calendar::weekday_first_of(ks.calendar_sunday_first);
    let from = week_start(first, monday);
    let to = from + Duration::days(41);
    let busy: Vec<NaiveDate> = calendar::entries(ks, from, to)
        .into_iter()
        .map(|d| d.0)
        .collect();
    let next = first + chrono::Months::new(1);
    let weeks = ((next - from).num_days() as f32 / 7.0).ceil().max(1.0);
    let step = vec2(all.width() / 7.0, (all.height() - 14.0) / weeks);
    for i in 0..7 {
        let day = from + Duration::days(i);
        let name = crate::i18n::day_letter(day);
        let at = pos2(all.left() + step.x * (i as f32 + 0.5), all.top() + 5.0);
        let font = FontId::proportional(10.5);
        ui.painter()
            .text(at, Align2::CENTER_CENTER, name, font, text_muted());
    }
    for i in 0..(weeks as i64 * 7) {
        let day = from + Duration::days(i);
        if day.month() != today.month() {
            continue;
        }
        let corner = vec2((i % 7) as f32 * step.x, 14.0 + (i / 7) as f32 * step.y);
        let cell = Rect::from_min_size(all.min + corner, step);
        let resp = ui.interact(cell, ui.scope_id().with(("day", day)), Sense::click());
        let r = (step.min_elem() * 0.5).min(15.0);
        let on = day == today;
        if on {
            ui.painter().circle_filled(cell.center(), r, accent_color());
        } else if resp.hovered() {
            ui.painter().circle_filled(cell.center(), r, fill_control());
        }
        let color = if on {
            crate::ui::theme::on_accent()
        } else {
            text_primary()
        };
        let font = FontId::new(
            12.0,
            if on {
                semibold_family()
            } else {
                egui::FontFamily::Proportional
            },
        );
        ui.painter()
            .text(cell.center(), Align2::CENTER_CENTER, day.day(), font, color);
        if busy.contains(&day) {
            let dot = cell.center() + vec2(0.0, (r - 3.0).min(10.0));
            ui.painter().circle_filled(
                dot,
                1.6,
                if on {
                    crate::ui::theme::on_accent()
                } else {
                    accent_color()
                },
            );
        }
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, day.said("%-d %B"))
        });
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            asked.day = Some(day);
        }
    }
}

fn tasks(ui: &mut Ui, ks: &mut KnowledgeSpace, today: NaiveDate, asked: &mut Asked) {
    let w = ui.available_width();
    let field = nsm::input_group(
        ui,
        "home_quick_add",
        IconKind::Plus,
        &mut ks.quick_add_input,
        crate::i18n::say("Add a to-do…"),
        w - 4.0,
    );
    if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        let raw = std::mem::take(&mut ks.quick_add_input);
        asked.dirty |= ks.quick_add_task(&raw, today);
        field.request_focus();
    }
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("home_tasks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut any = false;
            for task in ks.tasks.iter_mut().filter(|t| !t.done) {
                any = true;
                asked.dirty |= todo(
                    ui,
                    Id::unique(("home_t", task.id)),
                    &mut task.done,
                    &task.title,
                    None,
                )
                .0;
            }
            for note in ks.notes.iter_mut().filter(|n| !n.trashed) {
                // The page is only written to when a box is ticked.
                let mut done = Vec::new();
                for (i, b) in note.blocks.iter().enumerate() {
                    if b.kind != NotionBlockKind::Todo || b.checked || b.text.trim().is_empty() {
                        continue;
                    }
                    any = true;
                    let words = crate::engine::knowledge_inline::parse(&b.text);
                    let words: String = words.into_iter().map(|s| s.text).collect();
                    let id = Id::unique(("home_bt", b.id));
                    let mut checked = false;
                    let (ticked, open) = todo(ui, id, &mut checked, &words, Some(&note.title));
                    if ticked {
                        done.push((i, checked));
                    }
                    if open {
                        asked.page = Some(note.id);
                    }
                }
                if !done.is_empty() {
                    let note = &mut **note;
                    for (i, checked) in done {
                        note.blocks[i].checked = checked;
                    }
                    note.sync_body_from_blocks();
                    note.updated_at = Utc::now();
                    asked.dirty = true;
                }
            }
            if !any {
                quiet(ui, crate::i18n::say("Nothing left to do"));
            }
        });
}

/// A to-do with the page it is on. Returns whether it was ticked and whether the page was clicked.
fn todo(ui: &mut Ui, id: Id, done: &mut bool, text: &str, page: Option<&str>) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 24.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return (false, false);
    }
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ticked = nsm::motion::animated_check_button(&mut row, id, done, accent_color());
    let mut words = Rect::from_min_max(pos2(rect.left() + 26.0, rect.top()), rect.max);
    let mut open = false;
    if let Some(page) = page.filter(|_| rect.width() > 230.0) {
        let from = rect.right() - rect.width() * 0.3;
        let place = Rect::from_min_max(pos2(from, rect.top()), rect.max);
        let resp = ui.interact(place, id.with("page"), Sense::click());
        let color = if resp.hovered() {
            accent_ink()
        } else {
            text_muted()
        };
        clipped(ui.painter(), place, page, FontId::proportional(11.0), color);
        open = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
        words.max.x = from - 8.0;
    }
    clipped(
        ui.painter(),
        words,
        text,
        FontId::proportional(12.5),
        text_primary(),
    );
    (ticked, open)
}

fn recent(ui: &mut Ui, ks: &mut KnowledgeSpace, asked: &mut Asked) {
    enum What {
        Page(Uuid, String),
        Notebook(Uuid, [u8; 3]),
    }
    let mut all: Vec<(DateTime<Utc>, String, What)> = Vec::new();
    for n in ks.notes.iter().filter(|n| !n.trashed) {
        let icon = if n.icon.is_empty() {
            "◇".to_owned()
        } else {
            n.icon.clone()
        };
        all.push((n.updated_at, n.title.clone(), What::Page(n.id, icon)));
    }
    for (id, name, at, color) in &ks.home_feed.notebooks {
        all.push((*at, name.clone(), What::Notebook(*id, *color)));
    }
    all.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    if all.is_empty() {
        quiet(
            ui,
            crate::i18n::say("Pages and notebooks you change show up here"),
        );
        return;
    }
    let area = ui.available_rect_before_wrap();
    let cols = (area.width() / 240.0).floor().max(1.0);
    let lines = ((area.height() + 2.0) / 34.0).floor().max(1.0) as usize;
    let wide = (area.width() - 16.0 * (cols - 1.0)) / cols;
    all.truncate(lines * cols as usize);
    for (c, part) in all.chunks(lines).enumerate() {
        let corner = area.min + vec2(c as f32 * (wide + 16.0), 0.0);
        let place = Rect::from_min_size(corner, vec2(wide, area.height()));
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("recent", c))
                .max_rect(place),
        );
        ui.spacing_mut().item_spacing.y = 2.0;
        for (at, name, what) in part {
            let name = if name.trim().is_empty() {
                crate::i18n::say("Untitled")
            } else {
                name
            };
            let hit = line(&mut ui, 32.0, name, |p, r| {
                let badge = Rect::from_min_size(r.min + vec2(0.0, 4.0), Vec2::splat(24.0));
                match what {
                    What::Page(_, icon) => {
                        p.rect_filled(badge, BADGE_ROUND, fill_soft());
                        let font = FontId::proportional(13.0);
                        p.text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            icon,
                            font,
                            accent_ink(),
                        );
                    }
                    What::Notebook(_, [red, green, blue]) => {
                        let book = badge.shrink2(vec2(3.5, 1.0));
                        p.rect_filled(book, 3, Color32::from_rgb(*red, *green, *blue));
                        let spine = book.with_max_x(book.left() + 3.5);
                        p.rect_filled(
                            spine,
                            CornerRadius {
                                nw: 3,
                                sw: 3,
                                ne: 0,
                                se: 0,
                            },
                            Color32::from_black_alpha(50),
                        );
                    }
                }
                let when = p.layout_no_wrap(ago(*at), FontId::proportional(11.0), text_muted());
                let edge = r.right() - when.size().x;
                p.galley(
                    pos2(edge, r.center().y - when.size().y * 0.5),
                    when,
                    text_muted(),
                );
                let words = Rect::from_min_max(
                    pos2(badge.right() + 9.0, r.top()),
                    pos2(edge - 8.0, r.bottom()),
                );
                clipped(p, words, name, FontId::proportional(13.0), text_primary());
            });
            if let What::Notebook(id, _) = what {
                super::zoom::place(ui.ctx(), super::zoom::notebook(*id), hit.rect);
            }
            if hit.clicked() {
                match what {
                    What::Page(id, _) => asked.page = Some(*id),
                    What::Notebook(id, _) => ks.wants = Some(Wants::Notebook(*id)),
                }
            }
        }
    }
}

/// How long ago, in as few letters as possible.
fn ago(at: DateTime<Utc>) -> String {
    let min = (Utc::now() - at).num_minutes();
    match min {
        ..1 => "now".into(),
        1..60 => crate::i18n::fill("{min} min", &[&min]),
        60..1440 => format!("{} h", min / 60),
        1440..10080 => format!("{} d", min / 1440),
        _ => at.with_timezone(&chrono::Local).said("%-d %b"),
    }
}

fn databases(ui: &mut Ui, ks: &KnowledgeSpace, asked: &mut Asked) {
    if ks.bases.is_empty() {
        quiet(
            ui,
            crate::i18n::say("Readings, projects, expenses: anything with several of a kind"),
        );
        ui.add_space(6.0);
        if nsm::button(
            ui,
            "home_new_db",
            None,
            crate::i18n::say("New database"),
            ButtonVariant::Secondary,
            26.0,
        )
        .clicked()
        {
            asked.new_database = Some(NewBase::Empty);
        }
        return;
    }
    ScrollArea::vertical()
        .id_salt("home_dbs")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            for b in &ks.bases {
                let hit = line(ui, 26.0, &b.name, |p, r| {
                    let sign = Rect::from_min_size(r.min + vec2(0.0, 6.0), Vec2::splat(14.0));
                    paint_icon(p, sign, IconKind::Table, text_secondary());
                    let n = b.rows.len().to_string();
                    let font = FontId::proportional(11.5);
                    let side = p.text(
                        r.right_center(),
                        Align2::RIGHT_CENTER,
                        n,
                        font,
                        text_muted(),
                    );
                    let words = Rect::from_min_max(
                        pos2(sign.right() + 8.0, r.top()),
                        pos2(side.left() - 8.0, r.bottom()),
                    );
                    clipped(
                        p,
                        words,
                        &b.name,
                        FontId::proportional(12.5),
                        text_primary(),
                    );
                });
                if hit.clicked() {
                    asked.database = Some(b.id);
                }
            }
        });
}

fn templates(ui: &mut Ui, asked: &mut Asked) {
    ScrollArea::vertical()
        .id_salt("home_templates")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            for t in NotionTemplate::ALL {
                let hit = line(ui, 26.0, crate::i18n::say(t.label()), |p, r| {
                    let at = r.left_center() + vec2(7.0, 0.0);
                    p.text(
                        at,
                        Align2::CENTER_CENTER,
                        t.icon(),
                        FontId::proportional(13.0),
                        accent_ink(),
                    );
                    let words = r.with_min_x(r.left() + 22.0);
                    clipped(
                        p,
                        words,
                        crate::i18n::say(t.label()),
                        FontId::proportional(12.5),
                        text_primary(),
                    );
                });
                if hit.clicked() {
                    asked.template = Some(t);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(kind: HomeWidget, w: u8, h: u8) -> HomeTile {
        HomeTile { kind, w, h }
    }

    #[test]
    fn tiles_fill_gaps_and_never_overlap() {
        use HomeWidget as W;
        let all = [
            tile(W::Today, 2, 2),
            tile(W::Cards, 2, 1),
            tile(W::Month, 2, 2),
            tile(W::Recent, 2, 1),
            tile(W::Tasks, 6, 3),
        ];
        assert_eq!(pack(&all, 6), [(0, 0), (2, 0), (4, 0), (2, 1), (0, 2)]);
        for cols in 2..=6 {
            let mut cells = std::collections::HashSet::new();
            for (t, (x, y)) in all.iter().zip(pack(&all, cols)) {
                for c in 0..usize::from(t.w).min(cols) {
                    for r in 0..usize::from(t.h) {
                        assert!(x + c < cols && cells.insert((x + c, y + r)));
                    }
                }
            }
        }
    }

    #[test]
    fn a_tile_goes_where_it_is_dropped() {
        use HomeWidget as W;
        let all = [
            tile(W::Today, 2, 2),
            tile(W::Cards, 2, 1),
            tile(W::Month, 2, 2),
        ];
        let grid = Grid::new(6.0 * 150.0 + 5.0 * GAP);
        let to_end = moved(&all, 0, grid.at((4, 0)), &grid);
        assert_eq!(to_end[2].kind, W::Today);
        assert_eq!(moved(&all, 0, vec2(20.0, 10.0), &grid), all);
    }

    #[test]
    fn sizes_snap_and_stay_useful() {
        let grid = Grid::new(1000.0);
        assert_eq!(grid.snapped(HomeWidget::Month, vec2(10.0, 10.0)), (2, 2));
        let wide = grid.size(&tile(HomeWidget::Recent, 4, 2));
        assert_eq!(
            grid.snapped(HomeWidget::Recent, wide + vec2(20.0, -20.0)),
            (4, 2)
        );
        assert_eq!(
            grid.snapped(HomeWidget::Cards, vec2(9000.0, 9000.0)),
            (6, MOST_ROWS)
        );
    }

    #[test]
    fn every_tile_draws_in_every_size() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::theme::base_font_definitions());
        let mut ks = KnowledgeSpace::empty();
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        for i in 0..30 {
            ks.quick_add_task(&format!("Task {i} tomorrow"), today);
        }
        for wide in [340.0, 700.0, 1100.0] {
            for (w, h) in [(1, 1), (2, 1), (2, 2), (4, 4)] {
                ks.home = HomeWidget::ALL
                    .map(|k| {
                        let least = k.least();
                        tile(k, w.max(least.0), h.max(least.1))
                    })
                    .into();
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(wide, 3000.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    tiles(ui, &mut ks, today);
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty());
            }
        }
    }
}
