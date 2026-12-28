//! Tables in text documents: typing in cells, choosing several, and how they look.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke, Ui, pos2,
    vec2,
};

use super::inline_objects::page_object;
use crate::engine::richtext::{BOLD, CharStyle, STRIKE, UNDERLINE, u32_rgb};
use crate::engine::wordcraft::{DocTable, DocTableStyle, follow};
use crate::i18n::say;
use crate::ui::icons::{IconKind, dark_icon_button};
use crate::ui::spoken::Tip as _;
use crate::ui::text_editor::{FontBook, swatches};
use crate::ui::theme::*;
use crate::ui::widgets::{clean_context_menu, cmd_row, menu_divider, paper_menu, tool_chip};

type Cell = (usize, usize);

/// The cells chosen in the table being edited, from corner to corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chosen {
    pub table: u32,
    pub a: Cell,
    pub b: Cell,
    pass: u64,
}

impl Chosen {
    fn has(&self, (r, c): Cell) -> bool {
        let within = |x: usize, a: usize, b: usize| (a.min(b)..=a.max(b)).contains(&x);
        within(r, self.a.0, self.b.0) && within(c, self.a.1, self.b.1)
    }
}

fn chosen_id() -> egui::Id {
    egui::Id::unique("word_table_chosen")
}

/// The cells the buttons above the page are for, while a table is being edited.
pub fn chosen(ctx: &egui::Context) -> Option<Chosen> {
    let kept = ctx.data(|d| d.get_temp::<Chosen>(chosen_id()))?;
    (kept.pass + 2 >= ctx.cumulative_pass_nr()).then_some(kept)
}

/// What the page has to do with the table as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whole {
    #[default]
    Keep,
    Delete,
    Text,
}

/// How large and in which font letters without a look of their own are.
pub struct Letters<'a> {
    pub fonts: &'a FontBook,
    pub font: u16,
    pub size_pt: f32,
    /// Pixels for a point.
    pub scale: f32,
}

impl Letters<'_> {
    fn format(&self, style: CharStyle, color: Color32) -> egui::TextFormat {
        let font = if style.font == 0 {
            self.font
        } else {
            style.font
        };
        let size = style.points().unwrap_or(self.size_pt) * self.scale;
        let color = match style.color {
            0 => color,
            c => {
                let [r, g, b] = u32_rgb(c);
                Color32::from_rgb(r, g, b)
            }
        };
        let line = |flag| {
            let on = style.has(flag);
            if on {
                Stroke::new((size / 14.0).max(1.0), color)
            } else {
                Stroke::NONE
            }
        };
        egui::TextFormat {
            font_id: FontId::new(size, self.fonts.family(font, style.flags)),
            color,
            italics: false,
            underline: line(UNDERLINE),
            strikethrough: line(STRIKE),
            ..Default::default()
        }
    }
}

fn align(n: u8) -> Align {
    match n {
        1 => Align::Center,
        2 => Align::Max,
        _ => Align::Min,
    }
}

/// Shows a table, or the rows of it that stand on one page. True if it was changed.
pub fn render_inline_table(
    ui: &mut Ui,
    tbl: &mut DocTable,
    row_range: Option<(usize, usize)>,
    read_only: bool,
    letters: &Letters,
    whole: &mut Whole,
) -> bool {
    // Fixed ids: the tools appearing must not cost the clicked field its focus.
    let base = ui.scope_id().with(("table_edit", tbl.id));
    tbl.ensure_grid_invariants();
    let mut dirty = false;
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let kept = ctx.data(|d| d.get_temp::<Chosen>(chosen_id()));
    let kept = kept.filter(|c| c.table == tbl.id);
    let last = (tbl.rows.len() - 1, tbl.col_count() - 1);
    let inside = |c: Cell| (c.0.min(last.0), c.1.min(last.1));
    let mut sel = kept.map_or(
        Chosen {
            table: tbl.id,
            a: (0, 0),
            b: (0, 0),
            pass,
        },
        |c| Chosen {
            a: inside(c.a),
            b: inside(c.b),
            ..c
        },
    );
    let part = row_range.map_or(0, |(a, _)| a);
    let mut editing = false;
    page_object(
        ui,
        ("table", tbl.id, part),
        read_only,
        Margin::same(4),
        |ui, active| {
            editing = active;
            if part == 0 || active {
                head(
                    ui,
                    tbl,
                    base.with(("caption", part)),
                    read_only,
                    active,
                    sel,
                    &mut dirty,
                    whole,
                );
                ui.add_space(4.0);
            }
            dirty |= grid(
                ui, tbl, row_range, read_only, active, letters, base, &mut sel, whole,
            );
        },
    );
    if editing {
        sel.pass = pass;
        ctx.data_mut(|d| d.insert_temp(chosen_id(), sel));
    }
    dirty
}

#[allow(clippy::too_many_arguments)]
fn head(
    ui: &mut Ui,
    tbl: &mut DocTable,
    id: egui::Id,
    read_only: bool,
    active: bool,
    sel: Chosen,
    dirty: &mut bool,
    whole: &mut Whole,
) {
    ui.horizontal_wrapped(|ui| {
        if read_only {
            let caption = RichText::new(&tbl.caption).size(12.0).strong();
            ui.label(caption.color(text_primary()));
            return;
        }
        let caption = line_edit(&mut tbl.caption)
            .id(id)
            .frame(egui::Frame::NONE)
            .desired_width(132.0)
            .font(FontId::new(12.0, semibold_family()));
        *dirty |= ui.add(caption).changed();
        if !active {
            return;
        }
        let (r, c) = (sel.a.0.max(sel.b.0), sel.a.1.max(sel.b.1));
        if tool_chip(ui, "+ Row", false).clicked() {
            tbl.insert_row(r + 1);
            *dirty = true;
        }
        if tool_chip(ui, "+ Col", false).clicked() {
            tbl.insert_col(c + 1);
            *dirty = true;
        }
        for (label, tip, by) in [("W−", "Narrow column", -0.25), ("W+", "Widen column", 0.25)] {
            if tool_chip(ui, label, false).tip(tip).clicked() {
                tbl.adjust_col_weight(sel.a.1, by);
                *dirty = true;
            }
        }
        let style = tool_chip(ui, say(tbl.style.label()), false).tip("Table style");
        paper_menu(&style, |ui| {
            ui.set_max_width(320.0);
            ui.horizontal_wrapped(|ui| {
                for style in DocTableStyle::ALL {
                    if small_table(ui, style, tbl.style == style)
                        .tip(style.label())
                        .clicked()
                    {
                        tbl.style = style;
                        *dirty = true;
                        ui.close();
                    }
                }
            });
        });
        if tool_chip(ui, "Header", tbl.header_row).clicked() {
            tbl.header_row = !tbl.header_row;
            *dirty = true;
        }
        if tool_chip(ui, "Stripes", tbl.banded_rows).clicked() {
            tbl.banded_rows = !tbl.banded_rows;
            *dirty = true;
        }
        let look = tbl.look(sel.a.0, sel.a.1);
        let fill = tool_chip(ui, "Cell color", look.fill != 0);
        let mut color = None;
        paper_menu(&fill, |ui| {
            ui.set_max_width(230.0);
            swatches(ui, look.fill, say("No color"), &mut color);
        });
        if let Some(color) = color {
            tbl.restyle(sel.a, sel.b, |l| l.fill = color);
            *dirty = true;
        }
        let tip = say("Delete table");
        if dark_icon_button(ui, IconKind::Trash, false, tip, 22.0).clicked() {
            *whole = Whole::Delete;
        }
    });
}

/// A small drawing of a table in a style.
fn small_table(ui: &mut Ui, style: DocTableStyle, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(64.0, 44.0), Sense::click());
    if on || resp.hovered() {
        let line = if on { accent_color() } else { border_subtle() };
        ui.painter().rect_stroke(
            rect,
            6.0,
            Stroke::new(if on { 2.0_f32 } else { 1.0_f32 }, line),
            egui::StrokeKind::Inside,
        );
    }
    let area = rect.shrink2(vec2(8.0, 8.0));
    let high = area.height() / 4.0;
    for r in 0..4 {
        let top = area.top() + high * r as f32;
        let row = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), high));
        let fill = paper_of(style, r, r == 0, true);
        ui.painter().rect_filled(row, 0.0, fill);
        for c in 0..3 {
            let wide = area.width() / 3.0;
            let left = area.left() + wide * c as f32;
            let cell = Rect::from_min_size(pos2(left, top), vec2(wide, high));
            edges(
                ui.painter(),
                cell,
                style,
                Stroke::new(1.0_f32, line_of(style)),
            );
            let ink = if r == 0 && style == DocTableStyle::Bold {
                Color32::WHITE
            } else {
                text_muted()
            };
            let y = cell.center().y;
            let from = cell.left() + 3.0;
            ui.painter().line_segment(
                [pos2(from, y), pos2(from + wide * 0.5, y)],
                Stroke::new(1.0_f32, ink),
            );
        }
    }
    resp
}

fn line_of(style: DocTableStyle) -> Color32 {
    match style {
        DocTableStyle::Minimal => border_subtle().gamma_multiply(0.45),
        DocTableStyle::Accent => accent_color().gamma_multiply(0.45),
        _ => border_subtle(),
    }
}

/// The colour behind a row.
fn paper_of(style: DocTableStyle, row: usize, head: bool, banded: bool) -> Color32 {
    match style {
        DocTableStyle::Bold if head => accent_color(),
        DocTableStyle::Plain | DocTableStyle::Lines => Color32::TRANSPARENT,
        DocTableStyle::Accent if head => accent_color().gamma_multiply(0.18),
        _ if head => fill_soft(),
        _ if banded && row % 2 == 1 => fill_soft().gamma_multiply(0.45),
        _ => Color32::TRANSPARENT,
    }
}

fn edges(p: &egui::Painter, cell: Rect, style: DocTableStyle, line: Stroke) {
    match style {
        DocTableStyle::Plain => {}
        DocTableStyle::Lines => {
            p.hline(cell.x_range(), cell.bottom(), line);
        }
        _ => {
            p.rect_stroke(cell, 0.0, line, egui::StrokeKind::Middle);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn grid(
    ui: &mut Ui,
    tbl: &mut DocTable,
    row_range: Option<(usize, usize)>,
    read_only: bool,
    active: bool,
    letters: &Letters,
    base: egui::Id,
    sel: &mut Chosen,
    whole: &mut Whole,
) -> bool {
    let mut dirty = false;
    let cols = tbl.col_count().max(1);
    let rows = tbl.rows.len();
    let (from, to) = row_range.map_or((0, rows), |(a, b)| (a.min(rows), b.min(rows)));
    // The head is shown again where a table goes on over the page.
    let again = from > 0 && tbl.header_row;
    let shown: Vec<(usize, bool)> = again
        .then_some((0, true))
        .into_iter()
        .chain((from..to).map(|r| (r, false)))
        .collect();
    if from > 0 {
        let more = crate::i18n::fill(
            "{} (continued · rows {}–{})",
            &[&tbl.caption, &(from + 1), &to],
        );
        ui.label(RichText::new(more).size(10.5).italics().color(text_muted()));
        ui.add_space(2.0);
    }
    let sum: f32 = tbl.col_weights.iter().sum::<f32>().max(0.1);
    let total = ui.available_width().max(160.0);
    let mut x = vec![0.0];
    for w in &tbl.col_weights {
        x.push(x[x.len() - 1] + total * w / sum);
    }
    // Rows are as high as their highest cell was when it was last drawn.
    let highs_id = base.with(("heights", from));
    let highs: Vec<f32> = ui.data(|d| d.get_temp(highs_id)).unwrap_or_default();
    let least = letters.size_pt * letters.scale * 1.3 + 8.0;
    let high = |i: usize| highs.get(i).copied().unwrap_or(least);
    let mut y = vec![0.0];
    for i in 0..shown.len() {
        y.push(y[y.len() - 1] + high(i));
    }
    let (area, _) = ui.allocate_exact_size(vec2(total, y[shown.len()]), Sense::hover());
    let mut now = vec![least; shown.len()];
    let line = Stroke::new(1.0_f32, line_of(tbl.style));
    let mut change = None;
    for (i, &(r, copy)) in shown.iter().enumerate() {
        for c in 0..cols {
            let (wide, deep) = (tbl.span_at(r, c) as usize, tbl.row_span_at(r, c) as usize);
            // A cell from the page before goes on here without its words.
            let goes_on = deep == 0 && i == 0 && !copy;
            if wide == 0 || (deep == 0 && !goes_on) {
                continue;
            }
            let right = (c + wide).min(cols);
            let foot = if goes_on {
                1 + (i + 1..shown.len())
                    .take_while(|n| tbl.row_span_at(shown[*n].0, c) == 0)
                    .count()
            } else if copy {
                1
            } else {
                deep.max(1)
            };
            let foot = (i + foot).min(shown.len());
            let cell = Rect::from_min_max(
                area.min + vec2(x[c], y[i]),
                area.min + vec2(x[right], y[foot]),
            );
            let look = tbl.look(r, c);
            let is_head = r == 0 && tbl.header_row;
            let paper = match look.fill {
                0 => paper_of(tbl.style, r, is_head, tbl.banded_rows),
                f => {
                    let [r, g, b] = u32_rgb(f);
                    Color32::from_rgb(r, g, b)
                }
            };
            ui.painter().rect_filled(cell, 0.0, paper);
            edges(ui.painter(), cell, tbl.style, line);
            if goes_on {
                continue;
            }
            let mut style = look.style;
            if is_head {
                style.flags |= BOLD;
            }
            let ink = if is_head && look.fill == 0 && tbl.style == DocTableStyle::Bold {
                Color32::WHITE
            } else if look.fill != 0 && look.style.color == 0 {
                let [r, g, b] = u32_rgb(look.fill);
                on_color(Color32::from_rgb(r, g, b))
            } else {
                text_primary()
            };
            let format = letters.format(style, ink);
            // Each stretch of letters in its own look.
            let own = tbl.cell_letters(r, c);
            let raw = tbl.rows[r][c].clone();
            let styled = |text: &str, wrap: f32, halign: Align| {
                let own = follow(&raw, &own, text);
                let mut job = egui::text::LayoutJob::default();
                let mut chars = text.char_indices().zip(own).peekable();
                while let Some(((from, _), look)) = chars.next() {
                    while chars.next_if(|(_, l)| *l == look).is_some() {}
                    let to = chars.peek().map_or(text.len(), |((at, _), _)| *at);
                    let mut look = look;
                    look.flags |= style.flags & BOLD;
                    let ink = match look.color {
                        0 => ink,
                        c => {
                            let [r, g, b] = u32_rgb(c);
                            Color32::from_rgb(r, g, b)
                        }
                    };
                    job.append(&text[from..to], 0.0, letters.format(look, ink));
                }
                if text.is_empty() {
                    job = egui::text::LayoutJob::single_section(String::new(), format.clone());
                }
                job.wrap.max_width = wrap;
                job.halign = halign;
                job
            };
            let words = base.with((r, c));
            let focused = ui.memory(|m| m.has_focus(words));
            let formula = tbl.rows[r][c].trim_start().starts_with('=');
            let room = cell.shrink2(vec2(6.0, 4.0));
            let kept: f32 = ui.data(|d| d.get_temp(words.with("high"))).unwrap_or(0.0);
            let down = (room.height() - kept).max(0.0) * f32::from(look.valign) / 2.0;
            let place = Rect::from_min_max(room.min + vec2(0.0, down), room.max);
            // Where the words do not reach, the cell itself takes the click.
            let whole_cell = (!read_only && !copy)
                .then(|| ui.interact(cell, words.with("cell"), Sense::click()));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(place));
            let at = align(look.align);
            let used = if read_only && !copy {
                // What may only be read can still be selected and copied.
                let text = tbl.display_cell(r, c);
                let job = styled(&text, place.width(), at);
                inner
                    .add(egui::Label::new(job).selectable(true))
                    .rect
                    .height()
            } else if copy || (formula && !focused) {
                let text = tbl.display_cell(r, c);
                let job = styled(&text, place.width(), at);
                let galley = inner.painter().layout_job(job);
                let size = galley.size();
                let left = place.left() + place.width() * at.to_factor();
                inner.painter().galley(pos2(left, place.top()), galley, ink);
                size.y
            } else {
                let mut layout = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                    ui.painter().layout_job(styled(text.as_str(), wrap, at))
                };
                let edit = egui::TextEdit::multiline(&mut tbl.rows[r][c])
                    .id(words)
                    .frame(egui::Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_rows(1)
                    .desired_width(place.width())
                    .align(Align2([at, Align::Min]))
                    .layouter(&mut layout);
                let resp = inner.add(edit);
                dirty |= resp.changed();
                if resp.changed() {
                    tbl.typed(r, c, &raw);
                }
                // The letters marked in the cell, kept while a button above the page is used.
                if resp.has_focus() {
                    let range = egui::TextEdit::load_state(ui.ctx(), words)
                        .and_then(|s| s.cursor.char_range());
                    let marked = range.map(|c| {
                        let (a, b) = (c.primary.index.0, c.secondary.index.0);
                        (a.min(b), a.max(b))
                    });
                    let at = marked.map_or((0, 0), |m| m);
                    ui.data_mut(|d| d.insert_temp(marked_id(), (tbl.id, r, c, at.0, at.1)));
                }
                if resp.gained_focus() || resp.clicked() {
                    let more = ui.input(|i| i.modifiers.shift) && active;
                    sel.b = (r, c);
                    if !more {
                        sel.a = (r, c);
                    }
                }
                if active && resp.dragged() {
                    sel.a = (r, c);
                    let to = resp.interact_pointer_pos().unwrap_or(cell.center()) - area.min;
                    let row = y
                        .iter()
                        .skip(1)
                        .position(|b| to.y < *b)
                        .unwrap_or(shown.len() - 1);
                    let col = x.iter().skip(1).position(|b| to.x < *b).unwrap_or(cols - 1);
                    sel.b = (shown[row].0, col);
                }
                clean_context_menu(&resp, "cell_menu", |ui| {
                    change = cell_menu(ui, tbl, *sel, (r, c)).or(change);
                });
                resp.rect.height()
            };
            if let Some(resp) = whole_cell {
                if resp.clicked() {
                    ui.memory_mut(|m| m.request_focus(words));
                    let more = ui.input(|i| i.modifiers.shift) && active;
                    sel.b = (r, c);
                    if !more {
                        sel.a = (r, c);
                    }
                }
                clean_context_menu(&resp, "cell_menu", |ui| {
                    change = cell_menu(ui, tbl, *sel, (r, c)).or(change);
                });
            }
            ui.data_mut(|d| d.insert_temp(words.with("high"), used));
            // Cells over several rows ask the last of them for more.
            let last = foot - 1;
            let above: f32 = (i..last).map(|n| now[n]).sum();
            now[last] = now[last].max(used + 8.0 - above);
            if active && sel.has((r, c)) {
                if sel.a != sel.b {
                    let tint = accent_color().gamma_multiply(0.14);
                    ui.painter().rect_filled(cell, 0.0, tint);
                }
                ui.painter().rect_stroke(
                    cell,
                    CornerRadius::ZERO,
                    Stroke::new(1.5_f32, accent_color()),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    let differs =
        highs.len() != now.len() || highs.iter().zip(&now).any(|(a, b)| (a - b).abs() > 0.5);
    if differs {
        ui.data_mut(|d| d.insert_temp(highs_id, now));
        ui.ctx()
            .request_discard("a table row became higher or lower");
    }
    if let Some(change) = change {
        dirty |= change.apply(tbl, sel, whole);
    }
    dirty
}

#[derive(Clone, Copy, Debug)]
enum Change {
    RowAbove,
    RowBelow,
    ColLeft,
    ColRight,
    DropRows,
    DropCols,
    Merge,
    Split,
    Sort(bool),
    Fill(u32),
    Align(u8),
    Valign(u8),
    Copy,
    Text,
}

impl Change {
    fn apply(self, tbl: &mut DocTable, sel: &mut Chosen, whole: &mut Whole) -> bool {
        let (r0, r1) = (sel.a.0.min(sel.b.0), sel.a.0.max(sel.b.0));
        let (c0, c1) = (sel.a.1.min(sel.b.1), sel.a.1.max(sel.b.1));
        match self {
            Self::RowAbove => tbl.insert_row(r0),
            Self::RowBelow => tbl.insert_row(r1 + 1),
            Self::ColLeft => tbl.insert_col(c0),
            Self::ColRight => tbl.insert_col(c1 + 1),
            Self::DropRows => (r0..=r1).rev().for_each(|r| tbl.delete_row(r)),
            Self::DropCols => (c0..=c1).rev().for_each(|c| tbl.delete_col(c)),
            Self::Merge => return tbl.merge_area((r0, c0), (r1, c1)),
            Self::Split => return tbl.split_cell(r0, c0),
            Self::Sort(down) => return tbl.sort_by(sel.b.1, down),
            Self::Fill(f) => tbl.restyle(sel.a, sel.b, |l| l.fill = f),
            Self::Align(n) => tbl.restyle(sel.a, sel.b, |l| l.align = n),
            Self::Valign(n) => tbl.restyle(sel.a, sel.b, |l| l.valign = n),
            Self::Copy => {
                if let Ok(mut board) = arboard::Clipboard::new() {
                    let _ = board.set_text(tbl.to_text());
                }
                return false;
            }
            Self::Text => {
                *whole = Whole::Text;
                return false;
            }
        }
        true
    }
}

fn cell_menu(ui: &mut Ui, tbl: &DocTable, sel: Chosen, here: Cell) -> Option<Change> {
    let mut out = None;
    let mut row = |ui: &mut Ui, icon, label: &str, change| {
        if cmd_row(ui, icon, label, false).clicked() {
            out = Some(change);
            ui.close();
        }
    };
    row(ui, IconKind::Plus, "Insert row above", Change::RowAbove);
    row(ui, IconKind::Plus, "Insert row below", Change::RowBelow);
    row(
        ui,
        IconKind::Plus,
        "Insert column to the left",
        Change::ColLeft,
    );
    row(
        ui,
        IconKind::Plus,
        "Insert column to the right",
        Change::ColRight,
    );
    menu_divider(ui);
    if sel.a != sel.b {
        row(ui, IconKind::Copy, "Merge cells", Change::Merge);
    }
    if tbl.span_at(here.0, here.1) > 1 || tbl.row_span_at(here.0, here.1) > 1 {
        row(ui, IconKind::Copy, "Split cell", Change::Split);
    }
    row(ui, IconKind::Swap, "Sort A to Z", Change::Sort(false));
    row(ui, IconKind::Swap, "Sort Z to A", Change::Sort(true));
    row(ui, IconKind::Copy, "Copy table", Change::Copy);
    row(ui, IconKind::AlignLeft, "Turn into text", Change::Text);
    menu_divider(ui);
    if cmd_row(ui, IconKind::Trash, "Delete rows", true).clicked() {
        out = Some(Change::DropRows);
        ui.close();
    }
    if cmd_row(ui, IconKind::Trash, "Delete columns", true).clicked() {
        out = Some(Change::DropCols);
        ui.close();
    }
    menu_divider(ui);
    let look = tbl.look(here.0, here.1);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (n, label) in ["Left", "Center", "Right"].into_iter().enumerate() {
            if tool_chip(ui, label, usize::from(look.align) == n).clicked() {
                out = Some(Change::Align(n as u8));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (n, label) in ["Top", "Middle", "Bottom"].into_iter().enumerate() {
            if tool_chip(ui, label, usize::from(look.valign) == n).clicked() {
                out = Some(Change::Valign(n as u8));
            }
        }
    });
    ui.add_space(4.0);
    let mut fill = None;
    ui.set_max_width(236.0);
    swatches(ui, look.fill, say("No color"), &mut fill);
    out.or(fill.map(Change::Fill))
}

/// Black or white, whichever is easier to read on a colour.
fn on_color(c: Color32) -> Color32 {
    let light = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if light > 150.0 {
        Color32::from_rgb(26, 26, 30)
    } else {
        Color32::WHITE
    }
}

fn marked_id() -> egui::Id {
    egui::Id::unique("cell_letters")
}

/// The letters marked inside one cell of a table: the table, the cell, and from where to where.
pub fn marked_letters(ctx: &egui::Context) -> Option<(u32, usize, usize, usize, usize)> {
    let m: (u32, usize, usize, usize, usize) = ctx.data(|d| d.get_temp(marked_id()))?;
    (m.3 < m.4).then_some(m)
}
