//! Databases of the Knowledge workspace: the view bar, its panels, the table and the board. The
//! other layouts are in `knowledge_db_views`.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use std::collections::BTreeMap;

use chrono::{Datelike, Duration, Months, NaiveDate};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Popup,
    PopupCloseBehavior, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2,
};
use uuid::Uuid;

use super::icons::{self, IconKind};
use super::knowledge_standalone::{
    bare_button, cal_hairline, one_line, soft_button, status_pill_color, tint_colors,
};
use super::nsm::{self, ButtonVariant};
use super::theme::*;
use super::widgets::{Trail, menu_item};
use crate::engine::knowledge_db::{
    DbFilter, DbFilterOp, DbReader, DbRelation, DbRollup, DbSort, DbView, is_checked, linked_ids,
    list_items, toggle_item, toggle_link,
};
use crate::engine::knowledge_inline::is_tag_char;
use crate::engine::knowledge_rows::{PageSource, TAGS, tag_title};
use crate::engine::knowledge_standalone::{
    BaseViewMode, CategoryTint, DbCalcKind, DbPropKind, KnowledgeBase, Page,
};

const ROW_H: f32 = 36.0;
const CELL_PAD: f32 = 8.0;
const PILL_H: f32 = 20.0;
/// Options shown at once in a picker; typing narrows the rest.
const PICKER_MAX: usize = 40;

#[derive(Default)]
pub struct Outcome {
    pub dirty: bool,
    pub open_row: Option<usize>,
}

/// The settings panel open under a database's view bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    None,
    Filter,
    Sort,
    Properties,
    Automations,
    /// Editing one property.
    Edit(String),
}

fn panel_id(base: Uuid, compact: bool) -> Id {
    Id::unique(("kdb_panel", base, compact))
}

pub fn panel(ui: &Ui, base: Uuid, compact: bool) -> Panel {
    ui.data(|d| d.get_temp(panel_id(base, compact)))
        .unwrap_or_default()
}

pub fn set_panel(ui: &Ui, base: Uuid, compact: bool, panel: Panel) {
    ui.data_mut(|d| d.insert_temp(panel_id(base, compact), panel));
}

/// Kinds whose values make sensible Board columns.
pub fn groups(kind: DbPropKind) -> bool {
    matches!(
        kind,
        DbPropKind::Status
            | DbPropKind::Select
            | DbPropKind::MultiSelect
            | DbPropKind::Person
            | DbPropKind::Checkbox
    )
}

fn is_date(kind: DbPropKind) -> bool {
    matches!(
        kind,
        DbPropKind::Date | DbPropKind::CreatedTime | DbPropKind::EditedTime
    )
}

/// Adds a row that the current view will show: its "is" filters are filled in.
pub fn add_row(base: &mut KnowledgeBase, today: NaiveDate, group: Option<(&str, &str)>) -> usize {
    let mut row = BTreeMap::new();
    row.insert("Name".to_owned(), String::new());
    for col in &base.columns {
        let value = match base.effective_prop_kind(col) {
            DbPropKind::Status => base.status_options.first().cloned(),
            DbPropKind::Date if col == "Due" || col == "Start" => {
                Some(today.format("%Y-%m-%d").to_string())
            }
            _ => None,
        };
        if let Some(v) = value {
            row.insert(col.clone(), v);
        }
    }
    let view = &base.views[base.active_view_index()];
    if !view.match_any {
        for f in view.filters.iter().filter(|f| f.op == DbFilterOp::Is) {
            let kind = base.effective_prop_kind(&f.col);
            if !kind.is_computed() && kind != DbPropKind::Relation && !is_date(kind) {
                row.insert(f.col.clone(), f.value.clone());
            }
        }
    }
    if let Some((col, value)) = group {
        row.insert(col.to_owned(), value.to_owned());
    }
    base.rows.push(row);
    let ri = base.rows.len() - 1;
    base.run_automations_on_add(ri, today);
    ri
}

// ------------------------------------------------------------------------------------ view bar

pub fn view_bar(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    search: &mut String,
    today: NaiveDate,
    compact: bool,
) -> bool {
    let mut dirty = false;
    let open = panel(ui, base.id, compact);
    let mut next = open.clone();
    let full = ui.available_width();
    let actions_w = if compact { 236.0 } else { 520.0 };
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.allocate_ui(vec2((full - actions_w).max(160.0), 34.0), |ui| {
            ScrollArea::horizontal()
                .id_salt(("kdb_tabs", base.id, compact))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        dirty |= view_tabs(ui, base, compact);
                    });
                });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if nsm::button(
                ui,
                ("kdb_new", base.id, compact),
                Some(IconKind::Plus),
                crate::i18n::say("New"),
                ButtonVariant::Primary,
                28.0,
            )
            .clicked()
            {
                add_row(base, today, None);
                dirty = true;
            }
            let view = &base.views[base.active_view_index()];
            let counts = [
                (
                    Panel::Automations,
                    crate::i18n::say("Automate"),
                    base.automations.len(),
                ),
                (Panel::Properties, crate::i18n::say("Properties"), 0),
                (Panel::Sort, crate::i18n::say("Sort"), view.sorts.len()),
                (Panel::Filter, "Filter", view.filters.len()),
            ];
            for (target, name, count) in counts {
                if compact && matches!(target, Panel::Automations | Panel::Properties) {
                    continue;
                }
                let label = if count > 0 {
                    format!("{name} {count}")
                } else {
                    name.to_owned()
                };
                let variant = if open == target {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                };
                if nsm::button(
                    ui,
                    ("kdb_bar", base.id, compact, name),
                    None,
                    &label,
                    variant,
                    28.0,
                )
                .clicked()
                {
                    next = if open == target { Panel::None } else { target };
                }
            }
            if !compact {
                let _ = nsm::input_group(
                    ui,
                    ("kdb_search", base.id),
                    IconKind::Search,
                    search,
                    crate::i18n::say("Search…"),
                    128.0,
                );
            }
        });
    });
    if next != open {
        set_panel(ui, base.id, compact, next);
    }
    dirty
}

fn view_tabs(ui: &mut Ui, base: &mut KnowledgeBase, compact: bool) -> bool {
    let mut dirty = false;
    let names: Vec<(Uuid, String)> = base.views.iter().map(|v| (v.id, v.name.clone())).collect();
    let tabs: Vec<(Uuid, &str)> = names.iter().map(|(id, n)| (*id, n.as_str())).collect();
    let mut active = base.active_view;
    if nsm::button_group(ui, ("kdb_views", base.id, compact), &mut active, &tabs) {
        base.active_view = active;
        dirty = true;
    }

    let more = bare_button(ui, "⋯").tip("View options");
    Popup::menu(&more)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(200.0);
            let at = base.active_view_index();
            dirty |= ui
                .add(
                    line_edit(&mut base.views[at].name)
                        .hint_text(crate::i18n::say("View name"))
                        .desired_width(184.0),
                )
                .changed();
            nsm::divider(ui, Some(crate::i18n::say("Layout")));
            for mode in BaseViewMode::ALL {
                if ui
                    .selectable_label(base.views[at].mode == mode, crate::i18n::say(mode.label()))
                    .clicked()
                {
                    let view = &mut base.views[at];
                    // A name nobody chose follows the layout.
                    let old = view.mode.label();
                    if view.name == old || view.name == crate::i18n::say(old) {
                        view.name = crate::i18n::say(mode.label()).to_owned();
                    }
                    view.mode = mode;
                    dirty = true;
                    ui.close();
                }
            }
            dirty |= view_choices(ui, base, at);
            nsm::divider(ui, None);
            if ui
                .selectable_label(false, crate::i18n::say("Duplicate view"))
                .clicked()
            {
                let mut copy = base.views[at].clone();
                copy.id = Uuid::new_v4();
                copy.name = crate::i18n::fill("{} copy", &[&copy.name]);
                base.active_view = copy.id;
                base.views.insert(at + 1, copy);
                dirty = true;
                ui.close();
            }
            if base.views.len() > 1
                && ui
                    .selectable_label(false, crate::i18n::say("Delete view"))
                    .clicked()
            {
                base.views.remove(at);
                base.active_view = base.views[at.saturating_sub(1)].id;
                dirty = true;
                ui.close();
            }
        });

    let add = bare_button(ui, "+").tip("Add a view");
    Popup::menu(&add).show(|ui| {
        ui.set_min_width(148.0);
        for mode in BaseViewMode::ALL {
            if ui
                .selectable_label(false, crate::i18n::say(mode.label()))
                .clicked()
            {
                let view = DbView::new(crate::i18n::say(mode.label()), mode);
                base.active_view = view.id;
                base.views.push(view);
                dirty = true;
            }
        }
    });
    dirty
}

/// The properties a layout goes by.
fn view_choices(ui: &mut Ui, base: &mut KnowledgeBase, at: usize) -> bool {
    let mode = base.views[at].mode;
    let cols: Vec<(String, DbPropKind)> = base
        .columns
        .iter()
        .map(|c| (c.clone(), base.effective_prop_kind(c)))
        .collect();
    let mut dirty = false;
    let mut pick = |ui: &mut Ui,
                    title: &str,
                    none: Option<&str>,
                    now: &str,
                    fits: &dyn Fn(DbPropKind) -> bool| {
        let mut chosen = None;
        nsm::divider(ui, Some(title));
        if let Some(none) = none
            && ui.selectable_label(now.is_empty(), none).clicked()
        {
            chosen = Some(String::new());
        }
        for (col, _) in cols.iter().filter(|c| fits(c.1)) {
            if ui.selectable_label(now == col, col).clicked() {
                chosen = Some(col.clone());
            }
        }
        dirty |= chosen.is_some();
        chosen
    };
    if matches!(mode, BaseViewMode::Board | BaseViewMode::Chart) {
        let now = base.views[at].group_col().to_owned();
        if let Some(c) = pick(ui, crate::i18n::say("Group by"), None, &now, &groups) {
            base.views[at].group_by = c;
        }
    }
    if mode == BaseViewMode::Chart {
        let number = |k| {
            let kinds = [DbPropKind::Number, DbPropKind::Rating, DbPropKind::Progress];
            kinds.contains(&k) || matches!(k, DbPropKind::Formula | DbPropKind::Rollup)
        };
        let now = base.views[at].measure.clone();
        if let Some(c) = pick(
            ui,
            crate::i18n::say("Measure"),
            Some(crate::i18n::say("Number of rows")),
            &now,
            &number,
        ) {
            base.views[at].measure = c;
        }
    }
    if matches!(mode, BaseViewMode::Calendar | BaseViewMode::Timeline) {
        let now = base.date_col().unwrap_or_default();
        let title = if mode == BaseViewMode::Calendar {
            crate::i18n::say("Date")
        } else {
            crate::i18n::say("End")
        };
        if let Some(c) = pick(ui, title, None, &now, &is_date) {
            base.views[at].date_by = c;
        }
    }
    if mode == BaseViewMode::Timeline {
        let now = base.start_col().unwrap_or_default();
        if let Some(c) = pick(
            ui,
            "Start",
            Some(crate::i18n::say("No start")),
            &now,
            &is_date,
        ) {
            base.views[at].start_by = Some(c);
        }
    }
    dirty
}

// -------------------------------------------------------------------------------------- panels

/// What a new database is made of.
pub enum NewBase {
    Empty,
    Of(PageSource),
}

/// The choices behind "New database". `page` is the page on screen when it has pages in it.
pub fn new_menu(
    resp: &egui::Response,
    tags: &[(String, usize)],
    page: Option<(Uuid, String)>,
) -> Option<NewBase> {
    let mut out = None;
    let field = resp.id.with("tag");
    if resp.clicked() {
        resp.ctx.data_mut(|d| d.remove::<String>(field));
    }
    Popup::menu(resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            crate::ui::widgets::fit_menu(ui);
            let icon = Some(IconKind::Plus);
            let sub = Some(crate::i18n::say("Rows that you fill in"));
            if menu_item(ui, true, icon, "Empty database", sub, Trail::None).clicked() {
                out = Some(NewBase::Empty);
            }
            if let Some((id, title)) = page {
                let sub = Some(crate::i18n::say("The pages inside this page, as rows"));
                let icon = Some(IconKind::Page);
                let name = crate::i18n::fill("Pages in “{title}”", &[&title]);
                if menu_item(ui, false, icon, &name, sub, Trail::None).clicked() {
                    out = Some(NewBase::Of(PageSource::Under(id)));
                }
            }
            out = tag_list(ui, field, tags, None)
                .map(|t| NewBase::Of(PageSource::Tag(t)))
                .or(out.take());
            if out.is_some() {
                ui.close();
            }
        });
    out
}

/// Finds or types a tag.
fn tag_list(ui: &mut Ui, field: Id, tags: &[(String, usize)], now: Option<&str>) -> Option<String> {
    let mut out = None;
    ui.add_space(8.0);
    caption(ui, crate::i18n::say("Pages with a tag"), 220.0);
    let (typed, enter) = picker_field(ui, field, crate::i18n::say("Find or type a tag…"));
    let typed = typed.trim().trim_start_matches('#').to_owned();
    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
        let fits = tags.iter().filter(|t| nsm::contains_ascii_ci(&t.0, &typed));
        for (tag, count) in fits.take(PICKER_MAX) {
            let on = now.is_some_and(|n| n.eq_ignore_ascii_case(tag));
            if picker_row(ui, &format!("#{tag}   {count}"), on, false) {
                out = Some(tag.clone());
            }
        }
    });
    let known = tags.iter().find(|t| t.0.eq_ignore_ascii_case(&typed));
    let nearest = known.or_else(|| tags.iter().find(|t| nsm::contains_ascii_ci(&t.0, &typed)));
    if let Some((tag, _)) = nearest.filter(|_| enter && !typed.is_empty()) {
        out = Some(tag.clone());
    } else if known.is_none() && !typed.is_empty() {
        let clean: String = typed.chars().filter(|c| is_tag_char(*c)).collect();
        let label = crate::i18n::fill("Use the new tag #{clean}", &[&clean]);
        if !clean.is_empty() && (enter || ui.selectable_label(false, label).clicked()) {
            out = Some(clean);
        }
    }
    out
}

/// Says under the title which pages are the rows, and lets the reader choose others.
pub fn source_line(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    notes: &[Page],
    tags: &[(String, usize)],
) -> bool {
    let Some(source) = base.pages.clone() else {
        return false;
    };
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let text = match &source {
            PageSource::Tag(_) => crate::i18n::say("Every page tagged"),
            PageSource::Under(_) => crate::i18n::say("Every page in"),
        };
        ui.label(RichText::new(text).size(13.0).color(text_muted()));
        let name = match &source {
            PageSource::Tag(t) => format!("#{t}"),
            PageSource::Under(id) => notes.iter().find(|n| n.id == *id).map_or_else(
                || crate::i18n::say("a page that is gone").into(),
                |n| n.title.clone(),
            ),
        };
        let button = soft_button(ui, &name).tip("Choose which pages are shown");
        let field = button.id.with("tag");
        if button.clicked() {
            button.ctx.data_mut(|d| d.remove::<String>(field));
        }
        Popup::menu(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(248.0);
                let now = match &source {
                    PageSource::Tag(t) => Some(t.as_str()),
                    PageSource::Under(_) => None,
                };
                if let Some(tag) = tag_list(ui, field, tags, now) {
                    // Rows of the old choice are not deleted rows.
                    base.rows.clear();
                    base.seen.clear();
                    // A name nobody chose follows the tag.
                    if matches!(&source, PageSource::Tag(old) if base.name == tag_title(old)) {
                        base.name = tag_title(&tag);
                    }
                    base.pages = Some(PageSource::Tag(tag));
                    changed = true;
                    ui.close();
                }
            });
    });
    changed
}

/// Draws the open panel, if any. Automations stay with the caller.
pub fn show_panel(ui: &mut Ui, base: &mut KnowledgeBase, reader: &DbReader, compact: bool) -> bool {
    let open = panel(ui, base.id, compact);
    if matches!(open, Panel::None | Panel::Automations) {
        return false;
    }
    let mut dirty = false;
    ui.add_space(6.0);
    nsm::card(ui, None, None, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        dirty = match &open {
            Panel::Filter => filter_panel(ui, base),
            Panel::Sort => sort_panel(ui, base),
            Panel::Properties => properties_panel(ui, base, compact),
            Panel::Edit(col) => edit_panel(ui, base, reader, col, compact),
            Panel::None | Panel::Automations => false,
        };
    });
    dirty
}

fn caption(ui: &mut Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, ui.spacing().interact_size.y),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.label(RichText::new(text).size(12.0).color(text_muted()));
        },
    );
}

/// A drop-down that returns the option picked.
fn choose<T: PartialEq + Clone>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    current: &T,
    options: impl IntoIterator<Item = (T, String)>,
) -> Option<T> {
    let options: Vec<(T, String)> = options.into_iter().collect();
    let shown = options
        .iter()
        .find(|(v, _)| v == current)
        .map_or(crate::i18n::say("Choose…"), |(_, l)| l.as_str());
    let mut picked = None;
    egui::ComboBox::from_id_salt(salt)
        .width(width)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (value, label) in &options {
                if ui.selectable_label(value == current, label).clicked() && value != current {
                    picked = Some(value.clone());
                }
            }
        });
    picked
}

fn column_options(base: &KnowledgeBase) -> Vec<(String, String)> {
    base.columns
        .iter()
        .map(|c| {
            (
                c.clone(),
                format!("{}  {c}", base.effective_prop_kind(c).badge()),
            )
        })
        .collect()
}

fn filter_panel(ui: &mut Ui, base: &mut KnowledgeBase) -> bool {
    let mut dirty = false;
    let at = base.active_view_index();
    let cols = column_options(base);
    let kinds: Vec<DbPropKind> = base.views[at]
        .filters
        .iter()
        .map(|f| base.effective_prop_kind(&f.col))
        .collect();
    let statuses = base.status_options.clone();
    let (own, view) = (base.id, &mut base.views[at]);
    let mut remove = None;
    if view.filters.is_empty() {
        ui.label(
            RichText::new(crate::i18n::say(
                "Show only the rows that match. Dates understand today, tomorrow and yesterday.",
            ))
            .size(12.0)
            .color(text_muted()),
        );
    }
    for (i, f) in view.filters.iter_mut().enumerate() {
        let kind = kinds[i];
        ui.horizontal(|ui| {
            let word = match (i, view.match_any) {
                (0, _) => crate::i18n::say("Where"),
                (_, true) => crate::i18n::say("Or"),
                (_, false) => crate::i18n::say("And"),
            };
            caption(ui, word, 44.0);
            if let Some(col) = choose(ui, ("kdb_f_col", own, i), 148.0, &f.col, cols.clone()) {
                f.col = col;
                f.value.clear();
                dirty = true;
            }
            let ops = DbFilterOp::ALL.map(|o| (o, o.label(is_date(kind)).to_owned()));
            if let Some(op) = choose(ui, ("kdb_f_op", own, i), 128.0, &f.op, ops) {
                f.op = op;
                dirty = true;
            }
            if f.op.needs_value() {
                let fixed: Option<Vec<(String, String)>> = match kind {
                    DbPropKind::Checkbox => Some(vec![
                        ("true".into(), crate::i18n::say("Checked").into()),
                        ("false".into(), crate::i18n::say("Unchecked").into()),
                    ]),
                    DbPropKind::Status => {
                        Some(statuses.iter().map(|s| (s.clone(), s.clone())).collect())
                    }
                    _ => None,
                };
                if let Some(options) = fixed {
                    if let Some(v) = choose(ui, ("kdb_f_v", own, i), 128.0, &f.value, options) {
                        f.value = v;
                        dirty = true;
                    }
                } else {
                    let hint = if is_date(kind) {
                        crate::i18n::say("today or 2026-12-31")
                    } else {
                        crate::i18n::say("Value")
                    };
                    dirty |= ui
                        .add(line_edit(&mut f.value).hint_text(hint).desired_width(148.0))
                        .changed();
                }
            }
            if bare_button(ui, "×").tip("Remove filter").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        view.filters.remove(i);
        dirty = true;
    }
    ui.horizontal(|ui| {
        if soft_button(ui, crate::i18n::say("+ Add filter")).clicked() {
            view.filters.push(DbFilter {
                col: "Name".into(),
                ..Default::default()
            });
            dirty = true;
        }
        if view.filters.len() > 1 {
            dirty |= nsm::button_group(
                ui,
                ("kdb_match", own),
                &mut view.match_any,
                &[
                    (false, crate::i18n::say("Match all")),
                    (true, crate::i18n::say("Match any")),
                ],
            );
        }
    });
    dirty
}

fn sort_panel(ui: &mut Ui, base: &mut KnowledgeBase) -> bool {
    let mut dirty = false;
    let at = base.active_view_index();
    let cols = column_options(base);
    let (own, view) = (base.id, &mut base.views[at]);
    let mut remove = None;
    if view.sorts.is_empty() {
        ui.label(
            RichText::new(crate::i18n::say(
                "The first sort decides the order. Later ones break ties.",
            ))
            .size(12.0)
            .color(text_muted()),
        );
    }
    for (i, s) in view.sorts.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            caption(
                ui,
                if i == 0 {
                    crate::i18n::say("Sort by")
                } else {
                    crate::i18n::say("Then by")
                },
                52.0,
            );
            if let Some(col) = choose(ui, ("kdb_s_col", own, i), 148.0, &s.col, cols.clone()) {
                s.col = col;
                dirty = true;
            }
            dirty |= nsm::button_group(
                ui,
                ("kdb_s_dir", own, i),
                &mut s.descending,
                &[
                    (false, crate::i18n::say("Ascending")),
                    (true, crate::i18n::say("Descending")),
                ],
            );
            if bare_button(ui, "×").tip("Remove sort").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        view.sorts.remove(i);
        dirty = true;
    }
    if soft_button(ui, crate::i18n::say("+ Add sort")).clicked() {
        let unused = cols
            .iter()
            .find(|(c, _)| !view.sorts.iter().any(|s| s.col == *c))
            .map_or_else(|| "Name".to_owned(), |(c, _)| c.clone());
        view.sorts.push(DbSort {
            col: unused,
            descending: false,
        });
        dirty = true;
    }
    dirty
}

fn properties_panel(ui: &mut Ui, base: &mut KnowledgeBase, compact: bool) -> bool {
    let mut dirty = false;
    let at = base.active_view_index();
    for (col, label) in column_options(base) {
        ui.horizontal(|ui| {
            let mut shown = !base.views[at].hidden.contains(&col);
            ui.add_enabled_ui(col != "Name", |ui| {
                if nsm::checkbox(ui, ("kdb_p_show", base.id, &col), &mut shown, &label).changed() {
                    if shown {
                        base.views[at].hidden.retain(|h| *h != col);
                    } else {
                        base.views[at].hidden.push(col.clone());
                    }
                    dirty = true;
                }
            });
            if col == "Name" {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if soft_button(ui, crate::i18n::say("Edit")).clicked() {
                    set_panel(ui, base.id, compact, Panel::Edit(col.clone()));
                }
                if bare_button(ui, "↓").tip("Move right").clicked() {
                    dirty |= base.move_property(&col, true);
                }
                if bare_button(ui, "↑").tip("Move left").clicked() {
                    dirty |= base.move_property(&col, false);
                }
            });
        });
    }
    if soft_button(ui, crate::i18n::say("+ New property")).clicked() {
        new_property(ui, base, compact);
        dirty = true;
    }
    dirty
}

fn new_property(ui: &Ui, base: &mut KnowledgeBase, compact: bool) {
    let name = (1..)
        .map(|n| {
            if n == 1 {
                crate::i18n::say("Property").to_owned()
            } else {
                crate::i18n::fill("Property {n}", &[&n])
            }
        })
        .find(|n| !base.columns.contains(n))
        .unwrap_or_default();
    base.columns.push(name.clone());
    base.prop_types.insert(name.clone(), DbPropKind::Text);
    set_panel(ui, base.id, compact, Panel::Edit(name));
}

fn set_kind(base: &mut KnowledgeBase, reader: &DbReader, col: &str, kind: DbPropKind) {
    // Row ids mean nothing as text.
    if base.effective_prop_kind(col) == DbPropKind::Relation {
        for row in &mut base.rows {
            row.remove(col);
        }
        base.relations.remove(col);
    }
    base.prop_types.insert(col.to_owned(), kind);
    match kind {
        DbPropKind::Relation => {
            let target = reader.others().next().map_or(base.id, |b| b.id);
            base.relations
                .insert(col.to_owned(), DbRelation { target, via: None });
        }
        DbPropKind::Rollup => {
            let relation = base.relations.keys().next().cloned().unwrap_or_default();
            base.rollups
                .entry(col.to_owned())
                .or_insert_with(|| DbRollup {
                    relation,
                    property: "Name".into(),
                    calc: DbCalcKind::CountAll,
                });
        }
        DbPropKind::UniqueId => base.assign_unique_ids(),
        _ => {}
    }
}

fn edit_panel(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    reader: &DbReader,
    col: &str,
    compact: bool,
) -> bool {
    if !base.columns.iter().any(|c| c == col) {
        set_panel(ui, base.id, compact, Panel::None);
        return false;
    }
    let mut dirty = false;
    let kind = base.effective_prop_kind(col);
    let draft_id = Id::unique(("kdb_rename", base.id, col, compact));
    let mut draft: String = ui
        .data(|d| d.get_temp(draft_id))
        .unwrap_or_else(|| col.to_owned());
    ui.horizontal(|ui| {
        caption(ui, crate::i18n::say("Name"), 64.0);
        let resp = ui.add(line_edit(&mut draft).desired_width(196.0));
        if resp.lost_focus() && draft.trim() != col {
            if base.rename_property(col, &draft) {
                set_panel(ui, base.id, compact, Panel::Edit(draft.trim().to_owned()));
                dirty = true;
            } else {
                draft = col.to_owned();
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if soft_button(ui, crate::i18n::say("Done")).clicked() {
                set_panel(ui, base.id, compact, Panel::None);
            }
            if soft_button(ui, crate::i18n::say("Delete property")).clicked() {
                dirty |= base.delete_property(col);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(draft_id, draft));
    if !base.columns.iter().any(|c| c == col) {
        return dirty;
    }
    ui.horizontal(|ui| {
        caption(ui, crate::i18n::say("Type"), 64.0);
        let kinds =
            DbPropKind::ALL.map(|k| (k, format!("{}  {}", k.badge(), crate::i18n::say(k.label()))));
        if let Some(k) = choose(ui, ("kdb_kind", base.id, col), 196.0, &kind, kinds) {
            set_kind(base, reader, col, k);
            dirty = true;
        }
    });
    match base.effective_prop_kind(col) {
        DbPropKind::Formula => {
            ui.horizontal(|ui| {
                caption(ui, crate::i18n::say("Formula"), 64.0);
                let expr = base.col_formulas.entry(col.to_owned()).or_default();
                dirty |= ui
                    .add(
                        line_edit(expr)
                            .hint_text(crate::i18n::say(
                                "{Hours} * 10  or  if({Status}==Done, 1, 0)",
                            ))
                            .desired_width(320.0),
                    )
                    .changed();
            });
        }
        DbPropKind::Relation => dirty |= edit_relation(ui, base, reader, col),
        DbPropKind::Rollup => dirty |= edit_rollup(ui, base, reader, col),
        DbPropKind::Status => {
            ui.horizontal(|ui| {
                caption(ui, crate::i18n::say("Options"), 64.0);
                let mut text = base.status_options.join(", ");
                if ui.add(line_edit(&mut text).desired_width(320.0)).changed() {
                    base.status_options =
                        text.split(',').map(|s| s.trim_start().to_owned()).collect();
                    dirty = true;
                } else if base.status_options.iter().any(|s| s.trim().is_empty())
                    && !ui.memory(|m| m.focused().is_some())
                {
                    base.status_options.retain(|s| !s.trim().is_empty());
                    dirty = true;
                }
            });
        }
        DbPropKind::UniqueId => {
            ui.horizontal(|ui| {
                caption(ui, crate::i18n::say("Prefix"), 64.0);
                dirty |= ui
                    .add(line_edit(&mut base.unique_id_prefix).desired_width(96.0))
                    .changed();
            });
        }
        _ => {}
    }
    dirty
}

fn edit_relation(ui: &mut Ui, base: &mut KnowledgeBase, reader: &DbReader, col: &str) -> bool {
    let mut dirty = false;
    let rel = base.relations.get(col).cloned().unwrap_or_default();
    let mut next = rel.clone();
    let targets: Vec<(Uuid, String)> =
        std::iter::once((base.id, crate::i18n::say("This database").to_owned()))
            .chain(reader.others().map(|b| (b.id, b.name.clone())))
            .collect();
    ui.horizontal(|ui| {
        caption(ui, crate::i18n::say("Database"), 64.0);
        if let Some(t) = choose(ui, ("kdb_rel_t", base.id, col), 196.0, &rel.target, targets) {
            next = DbRelation {
                target: t,
                via: None,
            };
        }
    });
    // Relations over there that already point here can be shown from this side.
    let incoming: Vec<String> = reader
        .find(base, rel.target)
        .into_iter()
        .flat_map(|t| t.relations.iter().map(move |r| (t.id, r)))
        .filter(|(tid, (name, r))| {
            r.target == base.id && r.via.is_none() && !(*tid == base.id && *name == col)
        })
        .map(|(_, (name, _))| name.clone())
        .collect();
    if !incoming.is_empty() {
        ui.horizontal(|ui| {
            caption(ui, crate::i18n::say("Rows"), 64.0);
            let options = std::iter::once((None, crate::i18n::say("Choose rows here").to_owned()))
                .chain(incoming.into_iter().map(|n| {
                    (
                        Some(n.clone()),
                        crate::i18n::fill("Rows whose “{n}” links here", &[&n]),
                    )
                }));
            if let Some(via) = choose(ui, ("kdb_rel_v", base.id, col), 260.0, &rel.via, options) {
                next.via = via;
            }
        });
    }
    if next != rel {
        if next.target != rel.target {
            for row in &mut base.rows {
                row.remove(col);
            }
        }
        base.relations.insert(col.to_owned(), next);
        dirty = true;
    }
    dirty
}

fn edit_rollup(ui: &mut Ui, base: &mut KnowledgeBase, reader: &DbReader, col: &str) -> bool {
    let relations: Vec<(String, String)> = base
        .relations
        .keys()
        .map(|k| (k.clone(), k.clone()))
        .collect();
    if relations.is_empty() {
        ui.label(
            RichText::new(crate::i18n::say(
                "Add a Relation property first. A rollup reads the rows it links to.",
            ))
            .size(12.0)
            .color(text_muted()),
        );
        return false;
    }
    let roll = base.rollups.get(col).cloned().unwrap_or_default();
    let mut next = roll.clone();
    ui.horizontal(|ui| {
        caption(ui, crate::i18n::say("Relation"), 64.0);
        if let Some(r) = choose(
            ui,
            ("kdb_ro_r", base.id, col),
            196.0,
            &roll.relation,
            relations,
        ) {
            next.relation = r;
        }
    });
    let target = base
        .relations
        .get(&roll.relation)
        .and_then(|r| reader.find(base, r.target));
    if let Some(target) = target {
        ui.horizontal(|ui| {
            caption(ui, crate::i18n::say("Property"), 64.0);
            let cols = column_options(target);
            if let Some(p) = choose(ui, ("kdb_ro_p", base.id, col), 196.0, &roll.property, cols) {
                next.property = p;
            }
            let calcs =
                std::iter::once((DbCalcKind::None, crate::i18n::say("Show values").to_owned()))
                    .chain(
                        DbCalcKind::ALL
                            .into_iter()
                            .filter(|k| *k != DbCalcKind::Auto)
                            .map(|k| (k, crate::i18n::say(k.label()).to_owned())),
                    );
            if let Some(k) = choose(ui, ("kdb_ro_c", base.id, col), 148.0, &roll.calc, calcs) {
                next.calc = k;
            }
        });
    }
    let changed = next != roll;
    if changed {
        base.rollups.insert(col.to_owned(), next);
    }
    changed
}

// --------------------------------------------------------------------------------------- pills

pub fn pill_colors(text: &str) -> (Color32, Color32) {
    let known = status_pill_color(text);
    if known != text_secondary() {
        return (known.gamma_multiply(0.16), known);
    }
    let sum: usize = text
        .bytes()
        .map(|b| usize::from(b.to_ascii_lowercase()))
        .sum();
    let (fill, _, ink) = tint_colors(CategoryTint::ALL[sum % CategoryTint::ALL.len()], is_dark());
    (fill, ink)
}

/// Paints a pill from `at` (left, centre) and returns its width.
fn paint_pill(painter: &egui::Painter, at: egui::Pos2, text: &str) -> f32 {
    let (fill, ink) = pill_colors(text);
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(12.0), ink);
    let w = galley.size().x + 16.0;
    let rect = Rect::from_min_size(pos2(at.x, at.y - PILL_H / 2.0), vec2(w, PILL_H));
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    painter.galley(rect.center() - galley.size() / 2.0, galley, ink);
    w
}

fn pill(ui: &mut Ui, text: &str) {
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(12.0), text_primary())
        .size()
        .x
        + 16.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, PILL_H), Sense::hover());
    paint_pill(ui.painter(), r.left_center(), text);
}

/// The properties a card or list row shows: pills for choices, quiet text for the rest.
pub fn row_summary(
    ui: &mut Ui,
    base: &KnowledgeBase,
    reader: &DbReader,
    ri: usize,
    skip: &str,
    max: usize,
) {
    let view = &base.views[base.active_view_index()];
    let mut shown = 0;
    // Two dates side by side need their names.
    let date = |c: &&String| base.effective_prop_kind(c) == DbPropKind::Date;
    let dates = base.columns.iter().filter(date).count();
    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
    ui.spacing_mut().interact_size.y = PILL_H;
    for col in &base.columns {
        if shown == max {
            break;
        }
        if col == "Name" || col == skip || view.hidden.contains(col) {
            continue;
        }
        let kind = base.effective_prop_kind(col);
        let cell = reader.cell(base, ri, col);
        let text = cell.trim();
        if text.is_empty() {
            continue;
        }
        shown += 1;
        match kind {
            DbPropKind::Status | DbPropKind::Select => pill(ui, text),
            DbPropKind::MultiSelect | DbPropKind::Person | DbPropKind::Relation => {
                // The tag that every row here has says nothing about this one.
                let shared = match &base.pages {
                    Some(PageSource::Tag(t)) if col == TAGS => t.as_str(),
                    _ => "",
                };
                let own = list_items(text).filter(|t| !t.eq_ignore_ascii_case(shared));
                own.for_each(|t| pill(ui, t));
            }
            DbPropKind::Checkbox => {
                let mark = if is_checked(text) { "☑" } else { "☐" };
                quiet(ui, &format!("{mark} {col}"));
            }
            DbPropKind::Rating => quiet(ui, &"★".repeat(text.parse().unwrap_or(0).min(5))),
            DbPropKind::Progress => quiet(ui, &format!("{text}%")),
            DbPropKind::Number | DbPropKind::Formula | DbPropKind::Rollup => {
                quiet(ui, &format!("{col} {text}"));
            }
            DbPropKind::Date if dates > 1 => {
                quiet(ui, &format!("{col} {}", friendly_date(text)));
            }
            DbPropKind::Date => quiet(ui, &friendly_date(text)),
            DbPropKind::CreatedTime | DbPropKind::EditedTime => {
                quiet(ui, &crate::i18n::when::shown(text));
            }
            _ => quiet(ui, text),
        }
    }
}

/// "Dec 25, 2026"; text that is not a date stays as typed.
fn friendly_date(text: &str) -> String {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .map_or_else(|_| text.to_owned(), |d| d.said("%b %-d, %Y"))
}

/// Quiet text that keeps to one line, so that a date never breaks in the middle.
fn quiet(ui: &mut Ui, text: &str) {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, text_muted());
    let w = galley.size().x.min(ui.max_rect().width());
    let (r, resp) = ui.allocate_exact_size(vec2(w, PILL_H), Sense::hover());
    let whole = galley.size().x <= w;
    one_line(
        ui.painter(),
        r.expand2(vec2(1.0, 0.0)),
        text,
        FontId::proportional(11.5),
        text_muted(),
    );
    if !whole {
        resp.tip(text);
    }
}

// --------------------------------------------------------------------------------------- table

fn column_width(col: &str, kind: DbPropKind) -> f32 {
    match kind {
        _ if col == "Name" => 260.0,
        DbPropKind::Number | DbPropKind::Checkbox | DbPropKind::UniqueId => 104.0,
        DbPropKind::Rating | DbPropKind::Date | DbPropKind::Status => 128.0,
        DbPropKind::Relation | DbPropKind::MultiSelect | DbPropKind::Url | DbPropKind::Email => {
            196.0
        }
        _ => 148.0,
    }
}

pub fn table(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    reader: &DbReader,
    rows: &[usize],
    today: NaiveDate,
    compact: bool,
) -> Outcome {
    let mut out = Outcome::default();
    let at = base.active_view_index();
    let cols: Vec<(String, DbPropKind, f32)> = base
        .columns
        .iter()
        .filter(|c| !base.views[at].hidden.contains(c))
        .map(|c| {
            let k = base.effective_prop_kind(c);
            (c.clone(), k, column_width(c, k))
        })
        .collect();
    let content: f32 = cols.iter().map(|c| c.2).sum::<f32>() + ROW_H;
    let line = Stroke::new(1.0_f32, cal_hairline(is_dark()));
    let width = content.max(ui.available_width());
    let mut remove = None;
    let mut duplicate = None;
    let mut statuses: Vec<(usize, String)> = Vec::new();

    ScrollArea::horizontal()
        .id_salt(("kdb_table", base.id, compact))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Header.
            let (head, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
            let mut x = head.left();
            for (col, kind, w) in &cols {
                let rect = Rect::from_min_size(pos2(x, head.top()), vec2(*w, head.height()));
                out.dirty |= column_header(ui, base, rect, col, *kind, compact);
                x += w;
            }
            let plus = Rect::from_min_size(pos2(x, head.top()), vec2(ROW_H, head.height()));
            if glyph_button(ui, plus, "+", ("kdb_add_prop", base.id, compact))
                .tip("Add a property")
                .clicked()
            {
                new_property(ui, base, compact);
                out.dirty = true;
            }
            ui.painter().hline(head.x_range(), head.bottom(), line);

            // Rows. Those out of sight only take up space.
            for &ri in rows {
                let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let hovered = ui.rect_contains_pointer(rect);
                if hovered {
                    ui.painter()
                        .rect_filled(rect, 0.0, fill_soft().gamma_multiply(0.6));
                }
                ui.painter().hline(rect.x_range(), rect.bottom(), line);
                let salt = base.row_id(ri).unwrap_or_default();
                let mut x = rect.left();
                for (i, (col, kind, w)) in cols.iter().enumerate() {
                    let mut cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, ROW_H));
                    x += w;
                    if i == 0 && hovered {
                        let b = Rect::from_center_size(
                            pos2(cell.right() - 32.0, cell.center().y),
                            vec2(52.0, 24.0),
                        );
                        cell.max.x = b.left();
                        if ui
                            .put(
                                b,
                                egui::Button::new(
                                    RichText::new(crate::i18n::say("Open")).size(11.5),
                                ),
                            )
                            .clicked()
                        {
                            out.open_row = Some(ri);
                        }
                    }
                    let id = Id::unique(("kdb_cell", salt, col, compact));
                    let mut cell_ui = ui.new_child(
                        UiBuilder::new()
                            .id_salt(id)
                            .max_rect(cell)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    cell_ui.shrink_clip_rect(cell);
                    if cell_editor(&mut cell_ui, base, reader, ri, col, *kind, id) {
                        out.dirty = true;
                        if *kind == DbPropKind::Status {
                            let now = base.rows[ri].get(col).cloned().unwrap_or_default();
                            statuses.push((ri, now));
                        }
                    }
                }
                let more = Rect::from_min_size(pos2(x, rect.top()), vec2(ROW_H, ROW_H));
                let resp = glyph_button(ui, more, "⋯", ("kdb_row", salt, compact));
                Popup::menu(&resp).show(|ui| {
                    ui.set_min_width(132.0);
                    if ui
                        .selectable_label(false, crate::i18n::say("Open"))
                        .clicked()
                    {
                        out.open_row = Some(ri);
                    }
                    if ui
                        .selectable_label(false, crate::i18n::say("Duplicate"))
                        .clicked()
                    {
                        duplicate = Some(ri);
                    }
                    if ui
                        .selectable_label(false, crate::i18n::say("Delete"))
                        .clicked()
                    {
                        remove = Some(ri);
                    }
                });
            }

            // New row, then a calculation under each property.
            let (add, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(add, 0.0, fill_soft().gamma_multiply(0.6));
            }
            ui.painter().text(
                pos2(add.left() + CELL_PAD, add.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::say("+ New"),
                FontId::proportional(12.5),
                text_muted(),
            );
            ui.painter().hline(add.x_range(), add.bottom(), line);
            if resp.clicked() {
                add_row(base, today, None);
                out.dirty = true;
            }
            let (foot, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
            let mut x = foot.left();
            for (col, _, w) in &cols {
                let rect = Rect::from_min_size(pos2(x, foot.top()), vec2(*w, foot.height()));
                out.dirty |= calculation(ui, base, reader, rows, rect, col, compact);
                x += w;
            }
        });

    for (ri, status) in statuses {
        base.run_automations_on_status(ri, &status, today);
    }
    if let Some(ri) = duplicate {
        let mut copy = base.rows[ri].clone();
        // The copy is its own row, with its own page and number.
        copy.retain(|k, _| !k.starts_with('_'));
        for (col, kind, _) in &cols {
            if *kind == DbPropKind::UniqueId {
                copy.remove(col);
            }
        }
        base.rows.insert(ri + 1, copy);
        out.dirty = true;
    }
    if let Some(ri) = remove {
        base.rows.remove(ri);
        out.dirty = true;
    }
    out
}

fn glyph_button(
    ui: &Ui,
    rect: Rect,
    glyph: &str,
    salt: impl std::hash::Hash + std::fmt::Debug,
) -> egui::Response {
    let resp = ui.interact(rect, Id::unique(salt), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect.shrink(6.0), CornerRadius::same(4), fill_control());
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(13.0),
        text_muted(),
    );
    resp
}

fn column_header(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    rect: Rect,
    col: &str,
    kind: DbPropKind,
    compact: bool,
) -> bool {
    let mut dirty = false;
    let at = base.active_view_index();
    let resp = ui.interact(
        rect,
        Id::unique(("kdb_head", base.id, col, compact)),
        Sense::click(),
    );
    if resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(2.0, 2.0)),
            CornerRadius::same(4),
            fill_soft(),
        );
    }
    let arrow = match base.views[at].sorts.iter().find(|s| s.col == col) {
        Some(s) if s.descending => "  ↓",
        Some(_) => "  ↑",
        None => "",
    };
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.text(
        pos2(rect.left() + CELL_PAD, rect.center().y),
        Align2::LEFT_CENTER,
        kind.badge(),
        FontId::proportional(11.0),
        text_muted(),
    );
    p.text(
        pos2(rect.left() + CELL_PAD + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{col}{arrow}"),
        FontId::new(12.0, semibold_family()),
        text_secondary(),
    );
    Popup::menu(&resp).show(|ui| {
        ui.set_width(172.0);
        if col != "Name"
            && ui
                .selectable_label(false, crate::i18n::say("Edit property"))
                .clicked()
        {
            set_panel(ui, base.id, compact, Panel::Edit(col.to_owned()));
        }
        for (label, descending) in [
            (crate::i18n::say("Sort ascending"), false),
            (crate::i18n::say("Sort descending"), true),
        ] {
            if ui.selectable_label(false, label).clicked() {
                base.views[at].sorts = vec![DbSort {
                    col: col.to_owned(),
                    descending,
                }];
                dirty = true;
            }
        }
        if !arrow.is_empty()
            && ui
                .selectable_label(false, crate::i18n::say("Remove sort"))
                .clicked()
        {
            base.views[at].sorts.retain(|s| s.col != col);
            dirty = true;
        }
        if ui
            .selectable_label(false, crate::i18n::say("Filter by this"))
            .clicked()
        {
            let op = if groups(kind) {
                DbFilterOp::Is
            } else {
                DbFilterOp::Contains
            };
            base.views[at].filters.push(DbFilter {
                col: col.to_owned(),
                op,
                value: String::new(),
            });
            set_panel(ui, base.id, compact, Panel::Filter);
            dirty = true;
        }
        if col == "Name" {
            return;
        }
        nsm::divider(ui, None);
        if ui
            .selectable_label(false, crate::i18n::say("Move left"))
            .clicked()
        {
            dirty |= base.move_property(col, false);
        }
        if ui
            .selectable_label(false, crate::i18n::say("Move right"))
            .clicked()
        {
            dirty |= base.move_property(col, true);
        }
        if ui
            .selectable_label(false, crate::i18n::say("Hide in this view"))
            .clicked()
        {
            base.views[at].hidden.push(col.to_owned());
            dirty = true;
        }
    });
    dirty
}

fn calculation(
    ui: &Ui,
    base: &mut KnowledgeBase,
    reader: &DbReader,
    rows: &[usize],
    rect: Rect,
    col: &str,
    compact: bool,
) -> bool {
    let mut dirty = false;
    let text = base.column_calc_with(col, rows, |ri| reader.cell(base, ri, col).into_owned());
    let resp = ui.interact(
        rect,
        Id::unique(("kdb_calc", base.id, col, compact)),
        Sense::click(),
    );
    let shown = if !text.is_empty() {
        text.as_str()
    } else if resp.hovered() {
        crate::i18n::say("Calculate")
    } else {
        ""
    };
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .text(
            pos2(rect.left() + CELL_PAD, rect.center().y),
            Align2::LEFT_CENTER,
            shown,
            FontId::proportional(11.5),
            text_muted(),
        );
    let current = base.col_calcs.get(col).copied().unwrap_or(DbCalcKind::Auto);
    Popup::menu(&resp).show(|ui| {
        ui.set_min_width(148.0);
        for k in DbCalcKind::ALL.into_iter().chain([DbCalcKind::None]) {
            if ui
                .selectable_label(k == current, crate::i18n::say(k.label()))
                .clicked()
            {
                base.col_calcs.insert(col.to_owned(), k);
                dirty = true;
            }
        }
    });
    dirty
}

// --------------------------------------------------------------------------------------- cells

/// Draws and edits one cell inside `ui`, which is exactly the cell's rectangle.
pub fn cell_editor(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    reader: &DbReader,
    ri: usize,
    col: &str,
    kind: DbPropKind,
    id: Id,
) -> bool {
    let rect = ui.max_rect();
    let left = pos2(rect.left() + CELL_PAD, rect.center().y);
    let backlink = base.relations.get(col).is_some_and(|r| r.via.is_some());
    match kind {
        k if k.is_computed() => {
            let mut text = reader.cell(base, ri, col).into_owned();
            if matches!(k, DbPropKind::CreatedTime | DbPropKind::EditedTime) {
                text = crate::i18n::when::shown(&text);
            }
            ui.painter().text(
                left,
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(12.5),
                text_secondary(),
            );
            false
        }
        DbPropKind::Checkbox => {
            let mut on = is_checked(base.rows[ri].get(col).map_or("", String::as_str));
            ui.add_space(CELL_PAD);
            let changed =
                nsm::motion::animated_check_button(ui, id.with("chk"), &mut on, accent_color());
            if changed {
                base.rows[ri].insert(col.to_owned(), on.to_string());
            }
            changed
        }
        DbPropKind::Status
        | DbPropKind::Select
        | DbPropKind::MultiSelect
        | DbPropKind::Person
        | DbPropKind::Relation => {
            let text = reader.cell(base, ri, col).into_owned();
            let resp = ui.interact(rect, id, Sense::click());
            if resp.hovered() && !backlink {
                ui.painter()
                    .rect_filled(rect.shrink(2.0), CornerRadius::same(4), fill_soft());
            }
            let mut x = left.x;
            let single = matches!(kind, DbPropKind::Status | DbPropKind::Select);
            let whole = [text.trim()];
            let items: Vec<&str> = if single {
                whole.into_iter().filter(|t| !t.is_empty()).collect()
            } else {
                list_items(&text).collect()
            };
            for item in items {
                x += paint_pill(ui.painter(), pos2(x, left.y), item) + 4.0;
            }
            if backlink {
                resp.tip("Filled in from the other database");
                return false;
            }
            let next = if kind == DbPropKind::Relation {
                relation_picker(&resp, base, reader, ri, col)
            } else {
                option_picker(&resp, base, ri, col, kind)
            };
            next.is_some_and(|v| {
                base.rows[ri].insert(col.to_owned(), v);
                true
            })
        }
        DbPropKind::Date => {
            let mut text = base.rows[ri].get(col).cloned().unwrap_or_default();
            let resp = ui.interact(rect, id, Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect.shrink(2.0), CornerRadius::same(4), fill_soft());
            }
            let shown = friendly_date(&text);
            ui.painter().text(
                left,
                Align2::LEFT_CENTER,
                shown,
                FontId::proportional(12.5),
                text_primary(),
            );
            let changed = date_picker(&resp, &mut text);
            if changed {
                base.rows[ri].insert(col.to_owned(), text);
            }
            changed
        }
        DbPropKind::Rating => {
            let now: usize = base.rows[ri]
                .get(col)
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0);
            let mut picked = None;
            for star in 1..=5 {
                let r = Rect::from_center_size(
                    pos2(left.x + 8.0 + (star - 1) as f32 * 20.0, left.y),
                    vec2(20.0, 20.0),
                );
                let resp = ui.interact(r, id.with(star), Sense::click());
                let on = star <= now || resp.hovered();
                let (icon, ink) = if on {
                    (IconKind::StarFilled, status_warning())
                } else {
                    (IconKind::Star, text_muted())
                };
                icons::paint_icon(ui.painter(), r.shrink(3.0), icon, ink);
                if resp.clicked() {
                    // The current rating again clears it.
                    picked = Some(if star == now { 0 } else { star });
                }
            }
            picked.is_some_and(|n| {
                let text = if n == 0 { String::new() } else { n.to_string() };
                base.rows[ri].insert(col.to_owned(), text);
                true
            })
        }
        DbPropKind::Progress => {
            let now: f32 = base.rows[ri]
                .get(col)
                .and_then(|v| v.trim().trim_end_matches('%').parse().ok())
                .unwrap_or(0.0);
            let bar = Rect::from_min_max(
                pos2(left.x, left.y - 3.0),
                pos2(rect.right() - 48.0, left.y + 3.0),
            );
            let resp = ui.interact(bar.expand2(vec2(4.0, 8.0)), id, Sense::click_and_drag());
            let mut value = now;
            if let Some(p) = resp.interact_pointer_pos() {
                let share = ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
                value = (share * 20.0).round() * 5.0;
            }
            let share = (value / 100.0).clamp(0.0, 1.0);
            ui.painter().rect_filled(bar, 3.0, fill_control());
            let done = Rect::from_min_size(bar.min, vec2(bar.width() * share, bar.height()));
            ui.painter().rect_filled(done, 3.0, accent_color());
            ui.painter().text(
                pos2(rect.right() - CELL_PAD, left.y),
                Align2::RIGHT_CENTER,
                format!("{value:.0}%"),
                FontId::proportional(11.5),
                text_muted(),
            );
            let changed = (value - now).abs() > f32::EPSILON;
            if changed {
                base.rows[ri].insert(col.to_owned(), format!("{value:.0}"));
            }
            changed
        }
        _ => {
            let mut text = base.rows[ri].get(col).cloned().unwrap_or_default();
            let link = match kind {
                DbPropKind::Url if text.starts_with("http") => Some(text.clone()),
                DbPropKind::Email if text.contains('@') => Some(format!("mailto:{}", text.trim())),
                DbPropKind::Phone if !text.trim().is_empty() => {
                    let digits: String = text
                        .chars()
                        .filter(|c| c.is_ascii_digit() || *c == '+')
                        .collect();
                    Some(format!("tel:{digits}"))
                }
                _ => None,
            };
            let hint = match kind {
                DbPropKind::Url => "https://…",
                DbPropKind::Email => "name@example.com",
                _ if col == "Name" => crate::i18n::say("Untitled"),
                _ => "",
            };
            let family = if col == "Name" {
                semibold_family()
            } else {
                egui::FontFamily::Proportional
            };
            let room = if link.is_some() { 28.0 } else { 0.0 };
            let field = Rect::from_min_max(
                pos2(left.x, rect.top()),
                pos2(rect.right() - 4.0 - room, rect.bottom()),
            );
            let edit = line_edit(&mut text)
                .frame(Frame::NONE)
                .font(FontId::new(13.0, family))
                .hint_text(hint);
            let changed = ui.put(field, edit).changed();
            if let Some(url) = link {
                let r =
                    Rect::from_min_size(pos2(rect.right() - 32.0, rect.top()), vec2(28.0, ROW_H));
                if glyph_button(ui, r, "↗", id.with("go"))
                    .tip("Open")
                    .clicked()
                {
                    crate::ui::cloud_page::open_note_link(ui.ctx(), &url);
                }
            }
            if changed {
                base.rows[ri].insert(col.to_owned(), text);
            }
            changed
        }
    }
}

/// The search field at the top of a picker. Returns the text, and whether Enter was pressed.
fn picker_field(ui: &mut Ui, id: Id, hint: &str) -> (String, bool) {
    let mut q: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let resp = ui.add(
        line_edit(&mut q)
            .hint_text(hint)
            .margin(Margin::symmetric(8, 8))
            .desired_width(ui.available_width() - 16.0),
    );
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if !resp.has_focus() && !enter && ui.memory(|m| m.focused().is_none()) {
        resp.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(id, q.clone()));
    (q, enter)
}

/// Chooses or adds an option. Returns the cell's new text.
fn option_picker(
    resp: &egui::Response,
    base: &KnowledgeBase,
    ri: usize,
    col: &str,
    kind: DbPropKind,
) -> Option<String> {
    let mut next = None;
    let many = matches!(kind, DbPropKind::MultiSelect | DbPropKind::Person);
    let field = resp.id.with("find");
    if resp.clicked() {
        resp.ctx.data_mut(|d| d.remove::<String>(field));
    }
    Popup::menu(resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(220.0);
            let current = base.rows[ri].get(col).map_or("", String::as_str);
            let mut options = if kind == DbPropKind::Status {
                base.status_options.clone()
            } else {
                Vec::new()
            };
            for used in base.used_options(col) {
                if !options.iter().any(|o| o.eq_ignore_ascii_case(&used)) {
                    options.push(used);
                }
            }
            let (q, enter) = picker_field(ui, field, crate::i18n::say("Find or add…"));
            let typed = q.trim();
            let mut chosen: Option<String> = None;
            ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                let matching = options
                    .iter()
                    .filter(|o| nsm::contains_ascii_ci(o, typed))
                    .take(PICKER_MAX);
                for option in matching {
                    let on = if many {
                        list_items(current).any(|c| c.eq_ignore_ascii_case(option))
                    } else {
                        current.trim().eq_ignore_ascii_case(option)
                    };
                    if picker_row(ui, option, on, true) {
                        chosen = Some(option.clone());
                    }
                }
            });
            let new = !typed.is_empty() && !options.iter().any(|o| o.eq_ignore_ascii_case(typed));
            if new
                && (enter
                    || ui
                        .selectable_label(false, crate::i18n::fill("Add “{typed}”", &[&typed]))
                        .clicked())
            {
                // A comma would split one entry into two.
                chosen = Some(typed.replace(',', " "));
            } else if enter && !typed.is_empty() {
                chosen = options
                    .iter()
                    .find(|o| o.eq_ignore_ascii_case(typed))
                    .cloned();
            }
            if let Some(option) = chosen {
                if many {
                    let mut cell = current.to_owned();
                    toggle_item(&mut cell, &option);
                    next = Some(cell);
                    ui.data_mut(|d| d.remove::<String>(field));
                } else {
                    next = Some(option);
                    ui.close();
                }
            } else if !current.trim().is_empty()
                && ui
                    .selectable_label(false, crate::i18n::say("Clear"))
                    .clicked()
            {
                next = Some(String::new());
                ui.close();
            }
        });
    next
}

fn relation_picker(
    resp: &egui::Response,
    base: &KnowledgeBase,
    reader: &DbReader,
    ri: usize,
    col: &str,
) -> Option<String> {
    let mut next = None;
    let field = resp.id.with("find");
    if resp.clicked() {
        resp.ctx.data_mut(|d| d.remove::<String>(field));
    }
    Popup::menu(resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(220.0);
            let target = base
                .relations
                .get(col)
                .and_then(|r| reader.find(base, r.target));
            let Some(target) = target else {
                ui.label(crate::i18n::say(
                    "This database was deleted. Pick another under Edit property.",
                ));
                return;
            };
            let current = base.rows[ri].get(col).map_or("", String::as_str);
            let (q, _) = picker_field(ui, field, crate::i18n::say("Find a row…"));
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let mut any = false;
                let matching = (0..target.rows.len())
                    .filter(|&r| nsm::contains_ascii_ci(target.row_title(r), q.trim()))
                    .filter_map(|r| Some((r, target.row_id(r)?)))
                    .take(PICKER_MAX);
                for (r, id) in matching {
                    any = true;
                    let on = linked_ids(current).any(|x| x == id);
                    if picker_row(ui, target.row_title(r), on, false) {
                        let mut cell = current.to_owned();
                        toggle_link(&mut cell, id);
                        next = Some(cell);
                    }
                }
                if !any {
                    quiet(ui, crate::i18n::say("No rows found"));
                }
            });
        });
    next
}

fn picker_row(ui: &mut Ui, text: &str, on: bool, as_pill: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), fill_soft());
    }
    let at = pos2(rect.left() + CELL_PAD, rect.center().y);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if as_pill {
        paint_pill(&p, at, text);
    } else {
        p.text(
            at,
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(13.0),
            text_primary(),
        );
    }
    if on {
        let tick =
            Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(14.0, 14.0));
        icons::paint_icon(ui.painter(), tick, IconKind::Check, accent_ink());
    }
    resp.clicked()
}

fn date_picker(resp: &egui::Response, text: &mut String) -> bool {
    let mut changed = false;
    let month_id = resp.id.with("month");
    let today = chrono::Local::now().date_naive();
    let selected = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok();
    if resp.clicked() {
        resp.ctx
            .data_mut(|d| d.insert_temp(month_id, selected.unwrap_or(today)));
    }
    Popup::menu(resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(228.0);
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let shown: NaiveDate = ui.data(|d| d.get_temp(month_id)).unwrap_or(today);
            let first = shown.with_day(1).unwrap_or(shown);
            let mut month = first;
            changed |= ui
                .add(line_edit(text).hint_text("2026-12-31").desired_width(212.0))
                .changed();
            ui.horizontal(|ui| {
                if bare_button(ui, "‹").clicked() {
                    month = first.checked_sub_months(Months::new(1)).unwrap_or(first);
                }
                ui.label(
                    RichText::new(first.said("%B %Y"))
                        .size(13.0)
                        .family(semibold_family()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if bare_button(ui, "›").clicked() {
                        month = first.checked_add_months(Months::new(1)).unwrap_or(first);
                    }
                    if bare_button(ui, crate::i18n::say("Today")).clicked() {
                        *text = today.format("%Y-%m-%d").to_string();
                        changed = true;
                        ui.close();
                    }
                });
            });
            let start = first - Duration::days(i64::from(first.weekday().num_days_from_monday()));
            for week in 0..6 {
                ui.horizontal(|ui| {
                    for d in 0..7 {
                        let day = start + Duration::days(week * 7 + d);
                        let (r, cell) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
                        let picked = selected == Some(day);
                        let fill = if picked {
                            accent_color()
                        } else if cell.hovered() {
                            fill_control()
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                        let ink = if picked {
                            crate::ui::theme::on_accent()
                        } else if day == today {
                            accent_ink()
                        } else if day.month() == first.month() {
                            text_primary()
                        } else {
                            text_muted()
                        };
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            day.day(),
                            FontId::proportional(12.0),
                            ink,
                        );
                        if cell.clicked() {
                            *text = day.format("%Y-%m-%d").to_string();
                            changed = true;
                            ui.close();
                        }
                    }
                });
            }
            if !text.is_empty()
                && ui
                    .selectable_label(false, crate::i18n::say("Clear"))
                    .clicked()
            {
                text.clear();
                changed = true;
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(month_id, month));
        });
    changed
}

// --------------------------------------------------------------------------------------- board

/// A card in flight: its row, and the column it left.
#[derive(Clone)]
struct CardDrag {
    base: Uuid,
    row: usize,
    from: String,
}

pub fn board(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    reader: &DbReader,
    rows: &[usize],
    today: NaiveDate,
    compact: bool,
) -> Outcome {
    let mut out = Outcome::default();
    let col = base.views[base.active_view_index()].group_col().to_owned();
    let kind = base.effective_prop_kind(&col);
    let many = matches!(kind, DbPropKind::MultiSelect | DbPropKind::Person);
    let mut lanes: Vec<String> = match kind {
        DbPropKind::Status => base.status_options.clone(),
        DbPropKind::Checkbox => vec!["false".into(), "true".into()],
        _ => Vec::new(),
    };
    if kind != DbPropKind::Checkbox {
        for used in base.used_options(&col) {
            if !lanes.iter().any(|l| l.eq_ignore_ascii_case(&used)) {
                lanes.push(used);
            }
        }
    }
    // Each row's lanes, worked out once.
    let mut cards: Vec<Vec<usize>> = vec![Vec::new(); lanes.len() + 1];
    let none = lanes.len();
    for &ri in rows {
        let cell = base.rows[ri].get(&col).map_or("", String::as_str);
        let find = |v: &str| lanes.iter().position(|l| l.eq_ignore_ascii_case(v));
        if kind == DbPropKind::Checkbox {
            cards[usize::from(is_checked(cell))].push(ri);
        } else if many && !cell.trim().is_empty() {
            for lane in list_items(cell).filter_map(find) {
                cards[lane].push(ri);
            }
        } else {
            cards[find(cell.trim()).unwrap_or(none)].push(ri);
        }
    }
    if !cards[none].is_empty() || lanes.is_empty() {
        lanes.push(String::new());
    }

    let mut drop: Option<(CardDrag, String)> = None;
    let mut new_in: Option<String> = None;
    ScrollArea::horizontal()
        .id_salt(("kdb_board", base.id, compact))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (i, lane) in lanes.iter().enumerate() {
                    let resp = Frame::new()
                        .fill(fill_soft())
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(236.0);
                                ui.set_min_height(200.0);
                                ui.spacing_mut().item_spacing.y = 8.0;
                                let title = match (kind, lane.as_str()) {
                                    (_, "") => crate::i18n::fill("No {}", &[&col.to_lowercase()]),
                                    (DbPropKind::Checkbox, "true") => {
                                        crate::i18n::say("Checked").into()
                                    }
                                    (DbPropKind::Checkbox, _) => {
                                        crate::i18n::say("Unchecked").into()
                                    }
                                    _ => lane.clone(),
                                };
                                ui.horizontal(|ui| {
                                    pill(ui, &title);
                                    quiet(ui, &cards[i].len().to_string());
                                });
                                for &ri in &cards[i] {
                                    if card(ui, base, reader, ri, &col, lane, compact) {
                                        out.open_row = Some(ri);
                                    }
                                }
                                if soft_button(ui, crate::i18n::say("+ New")).clicked() {
                                    new_in = Some(lane.clone());
                                }
                            });
                        })
                        .response;
                    if resp
                        .dnd_hover_payload::<CardDrag>()
                        .is_some_and(|d| d.base == base.id && d.from != *lane)
                    {
                        ui.painter().rect_stroke(
                            resp.rect,
                            CornerRadius::same(12),
                            Stroke::new(2.0_f32, accent_color()),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if let Some(d) = resp.dnd_release_payload::<CardDrag>()
                        && d.base == base.id
                        && d.from != *lane
                    {
                        drop = Some(((*d).clone(), lane.clone()));
                    }
                }
            });
        });

    if let Some((drag, to)) = drop
        && let Some(row) = base.rows.get_mut(drag.row)
    {
        let cell = row.entry(col.clone()).or_default();
        if many {
            // Only the entry for the lane the card left is replaced.
            if !drag.from.is_empty() {
                toggle_item(cell, &drag.from);
            }
            if !to.is_empty() && !list_items(cell).any(|x| x.eq_ignore_ascii_case(&to)) {
                toggle_item(cell, &to);
            }
        } else {
            cell.clone_from(&to);
        }
        if kind == DbPropKind::Status {
            base.run_automations_on_status(drag.row, &to, today);
        }
        out.dirty = true;
    }
    if let Some(lane) = new_in {
        add_row(base, today, Some((&col, &lane)));
        out.dirty = true;
    }
    if let Some(d) = egui::DragAndDrop::payload::<CardDrag>(ui.ctx())
        && d.base == base.id
        && let Some(p) = ui.ctx().pointer_interact_pos()
    {
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("kdb_card_ghost"));
        paint_pill(
            &ui.ctx().layer_painter(layer),
            p + vec2(12.0, 0.0),
            base.row_title(d.row),
        );
    }
    out
}

/// Returns true when the card is clicked.
fn card(
    ui: &mut Ui,
    base: &KnowledgeBase,
    reader: &DbReader,
    ri: usize,
    group: &str,
    lane: &str,
    compact: bool,
) -> bool {
    let shown = Frame::new()
        .fill(card_fill())
        .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(212.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add(
                egui::Label::new(
                    RichText::new(base.row_title(ri))
                        .size(13.0)
                        .family(semibold_family())
                        .color(text_primary()),
                )
                .selectable(false)
                .wrap(),
            );
            ui.horizontal_wrapped(|ui| row_summary(ui, base, reader, ri, group, 5));
        });
    let id = Id::unique((
        "kdb_card",
        base.row_id(ri).unwrap_or_default(),
        lane,
        compact,
    ));
    let resp = ui.interact(shown.response.rect, id, Sense::click_and_drag());
    if resp.hovered() {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, text_muted()),
            egui::StrokeKind::Inside,
        );
    }
    resp.dnd_set_drag_payload(CardDrag {
        base: base.id,
        row: ri,
        from: lane.to_owned(),
    });
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 22).unwrap()
    }

    #[test]
    fn a_new_row_satisfies_the_views_own_filters() {
        let mut base = KnowledgeBase::sample();
        base.prepare();
        base.views[0].filters.push(DbFilter {
            col: "Priority".into(),
            op: DbFilterOp::Is,
            value: "High".into(),
        });
        let ri = add_row(&mut base, day(), Some(("Status", "Done")));
        assert_eq!(base.rows[ri]["Status"], "Done");
        let reader = DbReader::new(&[], &[], day());
        assert!(reader.visible_rows(&base, &base.views[0], "").contains(&ri));
    }

    #[test]
    fn every_view_and_panel_draws_and_settles() {
        let mut tasks = KnowledgeBase::sample();
        tasks.prepare();
        let others = [tasks];
        let mut base = KnowledgeBase::sample();
        base.prepare();
        for kind in DbPropKind::ALL {
            let col = format!("P {}", kind.label());
            base.columns.push(col.clone());
            let reader = DbReader::new(&others, &[], day());
            set_kind(&mut base, &reader, &col, kind);
        }
        base.prepare();
        let ctx = egui::Context::default();
        let mut panels = vec![Panel::Filter, Panel::Sort, Panel::Properties, Panel::None];
        panels.extend(base.columns.iter().map(|c| Panel::Edit(c.clone())));
        for p in panels {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let reader = DbReader::new(&others, &[], day());
                let mut search = String::new();
                set_panel(ui, base.id, false, p.clone());
                assert!(!view_bar(ui, &mut base, &mut search, day(), false));
                assert!(!show_panel(ui, &mut base, &reader, false), "{p:?}");
                let rows = reader.visible_rows(&base, &base.views[0], "");
                assert!(!table(ui, &mut base, &reader, &rows, day(), false).dirty);
                assert!(!board(ui, &mut base, &reader, &rows, day(), false).dirty);
                use crate::ui::knowledge_db_views as v;
                let scene = v::Scene {
                    reader: &reader,
                    rows: &rows,
                    notes: &[],
                    events: &[],
                    today: day(),
                    week_from: chrono::Weekday::Mon,
                    compact: false,
                };
                let layouts = [
                    v::calendar,
                    v::timeline,
                    v::gallery,
                    v::list,
                    v::chart,
                    v::form,
                    v::feed,
                ];
                for draw in layouts {
                    let before = base.rows.len();
                    assert!(!draw(ui, &mut base, &scene).dirty);
                    assert_eq!(base.rows.len(), before);
                }
            });
            out.textures_delta.clear();
        }
    }
}
