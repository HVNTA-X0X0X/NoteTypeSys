//! Shows Dataview queries and Bases inside a page.

use std::sync::Arc;

use eframe::egui::{self, Align, CornerRadius, Id, Layout, RichText, Sense, Stroke, Ui, vec2};
use uuid::Uuid;

use super::knowledge_blocks::LiveAct;
use super::knowledge_panes as panes;
use super::nsm;
use super::theme::{
    accent_color as accent, border_subtle, semibold_family, text_muted, text_primary,
};
use crate::engine::dataview::{self, Cell, Found, Kind, Line};
use crate::engine::knowledge_standalone::KnowledgeSpace;

type Seen = Arc<(u64, String, usize, Vec<String>, Result<Found, String>)>;

/// Shows what the query of a code block finds. Returns whether its text is to be shown, too.
pub fn show(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    at: (usize, usize),
    width: f32,
) -> (bool, Option<LiveAct>) {
    let block = &ks.notes[at.0].blocks[at.1];
    let own = ks.notes[at.0].id;
    let (edit_id, view_id) = (
        Id::unique(("dv_edit", block.id)),
        Id::unique(("dv_view", block.id)),
    );
    let mut edit = ui
        .data(|d| d.get_temp(edit_id))
        .unwrap_or(block.text.trim().is_empty());
    let mut view: usize = ui.data(|d| d.get_temp(view_id)).unwrap_or(0);
    let key = Id::unique(("dv_found", block.id));
    let seen = panes::pages_signature(&ks.notes);
    let found = ui
        .data(|d| d.get_temp::<Seen>(key))
        .filter(|f| f.0 == seen && f.1 == block.text && f.2 == view)
        .unwrap_or_else(|| {
            let (names, found) = match dataview::parse(&block.details, &block.text) {
                Ok(views) => {
                    view = view.min(views.len() - 1);
                    let names = views.iter().map(|v| v.name.clone()).collect();
                    (names, Ok(views[view].run(ks, Some(own))))
                }
                Err(e) => (Vec::new(), Err(e)),
            };
            let f: Seen = Arc::new((seen, block.text.clone(), view, names, found));
            ui.data_mut(|d| d.insert_temp(key, Arc::clone(&f)));
            f
        });
    let mut act = None;
    egui::Frame::new()
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            let w = (width - 24.0).max(160.0);
            ui.set_width(w);
            ui.horizontal(|ui| {
                if found.3.len() > 1 {
                    let names: Vec<_> = found.3.iter().map(String::as_str).enumerate().collect();
                    nsm::button_group(ui, ("dv_views", block.id), &mut view, &names);
                }
                if let Ok(f) = &found.4 {
                    let many = if f.count == 1 {
                        "{} result"
                    } else {
                        "{} results"
                    };
                    let text = RichText::new(crate::i18n::fill(many, &[&f.count]));
                    ui.label(text.size(12.0).color(text_muted()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = if edit {
                        crate::i18n::say("Hide query")
                    } else {
                        crate::i18n::say("Edit query")
                    };
                    let text = RichText::new(text).size(12.0).color(accent());
                    let button = ui.add(egui::Button::new(text).frame(false));
                    edit ^= button.clicked();
                });
            });
            ui.add_space(6.0);
            match &found.4 {
                Err(e) => {
                    ui.label(RichText::new(e).size(12.5).color(text_muted()));
                }
                Ok(f) if f.count == 0 => {
                    let none = RichText::new(crate::i18n::say("Nothing matches yet."));
                    ui.label(none.size(12.5).color(text_muted()));
                }
                Ok(f) => {
                    egui::ScrollArea::both()
                        .id_salt(("dv_scroll", block.id))
                        .max_height(440.0)
                        .min_scrolled_height(440.0)
                        .show(ui, |ui| result(ui, f, w, block.id, &mut act));
                }
            }
        });
    ui.data_mut(|d| {
        d.insert_temp(edit_id, edit);
        d.insert_temp(view_id, view);
    });
    (edit, act)
}

fn result(ui: &mut Ui, f: &Found, w: f32, id: Uuid, act: &mut Option<LiveAct>) {
    if f.kind == Kind::Table {
        table(ui, f, w, id, act);
        return;
    }
    for (name, lines) in &f.groups {
        heading(ui, name);
        match f.kind {
            Kind::Tasks => lines.iter().for_each(|l| task(ui, l, act)),
            Kind::Cards => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                    lines.iter().for_each(|l| card(ui, f, l, act));
                });
            }
            _ => {
                for l in lines {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new("•").color(text_muted()));
                        for (i, c) in l.cells.iter().enumerate().filter(|c| !c.1.parts.is_empty()) {
                            if i > 0 {
                                ui.label(RichText::new(":").size(13.5).color(text_muted()));
                            }
                            cell(ui, c, act);
                        }
                    });
                }
            }
        }
    }
}

fn heading(ui: &mut Ui, name: &str) {
    if !name.is_empty() {
        ui.add_space(6.0);
        let text = RichText::new(name).size(13.0).family(semibold_family());
        ui.label(text.color(text_primary()));
        ui.add_space(2.0);
    }
}

fn cell(ui: &mut Ui, c: &Cell, act: &mut Option<LiveAct>) {
    for (i, (text, page)) in c.parts.iter().enumerate() {
        let comma = if i + 1 < c.parts.len() { "," } else { "" };
        let shown = RichText::new(format!("{text}{comma}")).size(13.5);
        let Some(page) = page else {
            ui.label(shown.color(text_primary()));
            continue;
        };
        let link = egui::Label::new(shown.color(accent())).sense(Sense::click());
        let link = ui.add(link).on_hover_cursor(egui::CursorIcon::PointingHand);
        if link.clicked() {
            *act = Some(LiveAct::Open(*page, None));
        }
    }
}

fn table(ui: &mut Ui, f: &Found, w: f32, id: Uuid, act: &mut Option<LiveAct>) {
    let n = f.columns.len().max(1);
    let least = ((w - 14.0 * n as f32) / n as f32).max(72.0);
    for (g, (name, lines)) in f.groups.iter().enumerate() {
        heading(ui, name);
        egui::Grid::new(("dv_table", id, g))
            .num_columns(n)
            .min_col_width(least)
            .max_col_width(least.max(280.0))
            .spacing(vec2(14.0, 7.0))
            .striped(true)
            .show(ui, |ui| {
                let small = |t: &str| RichText::new(t).size(12.0).color(text_muted());
                for c in &f.columns {
                    ui.label(small(c).family(semibold_family()));
                }
                ui.end_row();
                for l in lines {
                    for c in &l.cells {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            cell(ui, c, act);
                        });
                    }
                    ui.end_row();
                }
                if g + 1 == f.groups.len() && !f.totals.is_empty() {
                    for t in &f.totals {
                        ui.label(small(t));
                    }
                    ui.end_row();
                }
            });
    }
}

fn task(ui: &mut Ui, l: &Line, act: &mut Option<LiveAct>) {
    let (Some(page), Some(task)) = (l.page, l.task) else {
        return;
    };
    ui.horizontal(|ui| {
        let (mark, resp) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::click());
        let mark = egui::Rect::from_center_size(mark.center(), vec2(16.0, 16.0));
        panes::todo_mark(ui, mark, l.done);
        if resp.clicked() {
            *act = Some(LiveAct::Toggle(page, task));
        }
        let text = l.cells.iter().flat_map(|c| &c.parts).map(|p| p.0.as_str());
        let text = RichText::new(text.collect::<String>()).size(13.5);
        let color = if l.done { text_muted() } else { text_primary() };
        let label = egui::Label::new(text.color(color)).sense(Sense::click());
        if ui.add(label).clicked() {
            *act = Some(LiveAct::Open(page, Some(task)));
        }
    });
}

fn card(ui: &mut Ui, f: &Found, l: &Line, act: &mut Option<LiveAct>) {
    egui::Frame::new()
        .fill(super::theme::fill_soft())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(180.0);
            ui.vertical(|ui| {
                for (i, c) in l.cells.iter().enumerate().filter(|c| !c.1.parts.is_empty()) {
                    if i > 0 {
                        let name = f.columns.get(i).map_or("", String::as_str);
                        ui.label(RichText::new(name).size(11.0).color(text_muted()));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        cell(ui, c, act);
                    });
                }
            });
        });
}
