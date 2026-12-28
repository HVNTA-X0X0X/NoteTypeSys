//! Relational database UI with table, board, gallery, calendar, list, timeline and chart views,
//! saved views, filters, sorts, formulas, relations, and rollups.

use crate::ui::spoken::Tip as _;
mod table;
mod views;

use table::*;
use views::*;

use std::collections::BTreeMap;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};
use uuid::Uuid;

use super::database_clipboard::{self, CellRange};
use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::*;
use crate::model::document::{
    DatabaseRow, DatabaseSchema, DatabaseViewKind, FilterGroup, FilterOp, FilterRule, PropValue,
    PropertyDef, PropertyType, RollupAgg, RowButton, RowButtonAction, SavedView, SortRule,
};

thread_local! {
    static DB_VIEW_CACHE: std::cell::RefCell<rustc_hash::FxHashMap<(Uuid, usize), (u64, std::sync::Arc<Vec<usize>>)>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
}

/// Clear cached database view row indices on memory trim.
pub(crate) fn clear_view_cache() {
    DB_VIEW_CACHE.with(|c| c.borrow_mut().clear());
}

#[derive(Default)]
pub struct DatabaseUiState {
    pub open: bool,
    pub active_db_idx: usize,
    pub show_filter_bar: bool,
    pub show_schema_bar: bool,
    pub new_prop_name: String,
    pub new_prop_kind: Option<PropertyType>,
    pub new_filter_val: String,
    pub new_view_name: String,
    pub cal_year: i32,
    pub cal_month: u32,
}

impl DatabaseUiState {
    pub fn ensure_cal(&mut self) {
        if self.cal_year == 0 {
            let now = chrono::Utc::now();
            self.cal_year = chrono::Datelike::year(&now);
            self.cal_month = chrono::Datelike::month(&now);
        }
    }
}

/// Render Relational Databases directly inside the unified NoteTypeSys Knowledge sheet.
pub fn show_embedded(ui: &mut Ui, app: &mut NoteSysApp) {
    let Some(doc_idx) = (!app.open_docs.is_empty()).then_some(app.active_tab) else {
        ui.label(crate::i18n::say(
            "Open a notebook to create and edit databases.",
        ));
        return;
    };
    let mut added = None;
    let mut export = false;
    ui.horizontal_wrapped(|ui| {
        if ui.button(crate::i18n::say("New database")).clicked() {
            let count = app.open_docs[doc_idx].notebook.databases.len() + 1;
            added = Some(crate::engine::knowledge_files::blank_database(
                crate::i18n::fill("Database {count}", &[&count]),
            ));
        }
        if ui.button(crate::i18n::say("Import CSV")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .pick_file()
        {
            match crate::engine::knowledge_files::read_csv(&path) {
                Ok(database) => added = Some(database),
                Err(error) => {
                    app.notify(crate::i18n::fill("CSV import failed: {error}", &[&error]))
                }
            }
        }
        if let Some(database) = app.open_docs[doc_idx]
            .notebook
            .databases
            .get(app.database_ui.active_db_idx)
        {
            export = !database.properties.is_empty()
                && ui.button(crate::i18n::say("Export view as CSV")).clicked();
        }
    });
    let doc = &mut app.open_docs[doc_idx];
    if let Some(database) = added {
        app.database_ui.active_db_idx = doc.notebook.databases.len();
        doc.notebook.databases.push(database);
        doc.notebook.touch();
        doc.dirty = true;
    }
    if doc.notebook.databases.is_empty() {
        ui.weak(crate::i18n::say(
            "Create a database or import a CSV to get started.",
        ));
        return;
    }
    if export {
        let all = &doc.notebook.databases;
        let db = &all[app.database_ui.active_db_idx];
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("Database.csv")
            .save_file()
        {
            let rows = if db.active_view < db.views.len() {
                db.filtered_sorted_row_indices(all, db.active_view)
            } else {
                (0..db.rows.len()).collect()
            };
            let result = crate::engine::knowledge_files::database_csv(db, all, &rows)
                .and_then(|bytes| crate::model::archive::write_file_atomically(&path, &bytes));
            match result {
                Ok(()) => app.notify("Exported the database view"),
                Err(error) => {
                    app.notify(crate::i18n::fill("CSV export failed: {error}", &[&error]))
                }
            }
        }
    }
    let db_count = app.open_docs[doc_idx].notebook.databases.len();
    if app.database_ui.active_db_idx >= db_count {
        app.database_ui.active_db_idx = 0;
    }
    ui.horizontal_wrapped(|ui| {
        for i in 0..db_count {
            let title = app.open_docs[doc_idx].notebook.databases[i].title.clone();
            if ui
                .selectable_label(app.database_ui.active_db_idx == i, title)
                .clicked()
            {
                app.database_ui.active_db_idx = i;
            }
        }
    });
    ui.separator();
    let active_db = app.database_ui.active_db_idx;
    let has_rel_or_rollup = app.open_docs[doc_idx].notebook.databases[active_db]
        .properties
        .iter()
        .any(|p| matches!(p.kind, PropertyType::Relation | PropertyType::Rollup));
    let changed = if !has_rel_or_rollup {
        let empty: &[DatabaseSchema] = &[];
        let db = &mut app.open_docs[doc_idx].notebook.databases[active_db];
        show_database_widget(ui, db, empty, &mut app.database_ui, false)
    } else {
        let all_dbs = app.open_docs[doc_idx].notebook.databases.clone();
        let db = &mut app.open_docs[doc_idx].notebook.databases[active_db];
        show_database_widget(ui, db, &all_dbs, &mut app.database_ui, false)
    };
    if changed {
        app.open_docs[doc_idx].dirty = true;
        app.open_docs[doc_idx].notebook.touch();
    }
}

pub fn show_window(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.database_ui.open {
        return;
    }
    let mut open = app.database_ui.open;
    super::sheets::show_native_sheet(
        ctx,
        "notesys_databases_sheet",
        crate::i18n::say("Databases"),
        &mut open,
        860.0,
        |ui| {
            show_embedded(ui, app);
        },
    );
    app.database_ui.open = open;
}

/// Renders either an inline database inside a page block or the full database view.
/// Returns `true` if `db` was mutated.
pub fn show_database_widget(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    st: &mut DatabaseUiState,
    compact: bool,
) -> bool {
    st.ensure_cal();
    let mut changed = false;
    if db.views.is_empty() {
        db.views.push(SavedView {
            id: Uuid::new_v4(),
            name: crate::i18n::say("Default Table").into(),
            kind: DatabaseViewKind::Table,
            filters: Vec::new(),
            match_any_filter: false,
            filter_groups: Vec::new(),
            sorts: Vec::new(),
            group_by: db
                .properties
                .iter()
                .find(|p| p.kind == PropertyType::Select)
                .map(|p| p.id),
            date_prop: db
                .properties
                .iter()
                .find(|p| p.kind == PropertyType::Date)
                .map(|p| p.id),
            chart_value: None,
            hidden_properties: Vec::new(),
        });
        changed = true;
    }
    if db.active_view >= db.views.len() {
        db.active_view = 0;
    }

    // Header + saved views bar
    ui.horizontal_wrapped(|ui| {
        changed |= ui
            .add(
                crate::ui::theme::line_edit(&mut db.title).desired_width(if compact {
                    140.0
                } else {
                    200.0
                }),
            )
            .changed();
        ui.separator();
        for (vi, v) in db.views.iter().enumerate() {
            let label = format!("{} ({})", v.name, crate::i18n::say(v.kind.label()));
            if ui.selectable_label(db.active_view == vi, label).clicked() {
                db.active_view = vi;
                changed = true;
            }
        }
        ui.menu_button(crate::i18n::say("+ View"), |ui| {
            ui.add(
                crate::ui::theme::line_edit(&mut st.new_view_name)
                    .hint_text(crate::i18n::say("View name…"))
                    .desired_width(140.0),
            );
            for kind in DatabaseViewKind::ALL {
                if ui.button(crate::i18n::say(kind.label())).clicked() {
                    let name = if st.new_view_name.trim().is_empty() {
                        crate::i18n::say(kind.label()).to_string()
                    } else {
                        std::mem::take(&mut st.new_view_name)
                    };
                    db.views.push(SavedView {
                        id: Uuid::new_v4(),
                        name,
                        kind,
                        filters: Vec::new(),
                        match_any_filter: false,
                        filter_groups: Vec::new(),
                        sorts: Vec::new(),
                        group_by: db
                            .properties
                            .iter()
                            .find(|p| p.kind == PropertyType::Select)
                            .map(|p| p.id),
                        date_prop: db
                            .properties
                            .iter()
                            .find(|p| p.kind == PropertyType::Date)
                            .map(|p| p.id),
                        chart_value: None,
                        hidden_properties: Vec::new(),
                    });
                    db.active_view = db.views.len() - 1;
                    changed = true;
                    ui.close();
                }
            }
        });
        ui.menu_button(crate::i18n::say("View options"), |ui| {
            let view = &mut db.views[db.active_view];
            changed |= ui.text_edit_singleline(&mut view.name).changed();
            let mut layout_idx = DatabaseViewKind::ALL
                .iter()
                .position(|k| *k == view.kind)
                .unwrap_or(0);
            let layout_labels: Vec<&str> = DatabaseViewKind::ALL
                .iter()
                .map(|k| crate::i18n::say(k.label()))
                .collect();
            if super::nsm::tabs(
                ui,
                ui.scope_id().with((view.id, "layout_smooth")),
                &mut layout_idx,
                &layout_labels,
            ) && let Some(&next_kind) = DatabaseViewKind::ALL.get(layout_idx)
            {
                view.kind = next_kind;
                changed = true;
            }
            if matches!(
                view.kind,
                DatabaseViewKind::Calendar | DatabaseViewKind::Timeline
            ) {
                changed |= property_picker(
                    ui,
                    (view.id, "date"),
                    crate::i18n::say("Date property"),
                    &mut view.date_prop,
                    db.properties
                        .iter()
                        .filter(|property| property.kind == PropertyType::Date),
                );
            }
            if view.kind == DatabaseViewKind::Board {
                changed |= property_picker(
                    ui,
                    (view.id, "group"),
                    crate::i18n::say("Group by"),
                    &mut view.group_by,
                    db.properties
                        .iter()
                        .filter(|property| property.kind == PropertyType::Select),
                );
            }
            ui.menu_button(crate::i18n::say("Visible properties"), |ui| {
                for property in &db.properties {
                    let mut visible = !view.hidden_properties.contains(&property.id);
                    if ui.checkbox(&mut visible, &property.name).changed() {
                        if visible {
                            view.hidden_properties.retain(|id| *id != property.id);
                        } else {
                            view.hidden_properties.push(property.id);
                        }
                        changed = true;
                    }
                }
            });
            if ui.button(crate::i18n::say("Duplicate view")).clicked() {
                let mut copy = view.clone();
                copy.id = Uuid::new_v4();
                copy.name.push_str(" copy");
                db.views.push(copy);
                db.active_view = db.views.len() - 1;
                changed = true;
                ui.close();
            }
        });
        if ui
            .selectable_label(st.show_filter_bar, crate::i18n::say("Filter & Sort"))
            .clicked()
        {
            st.show_filter_bar = !st.show_filter_bar;
        }
        if ui
            .selectable_label(st.show_schema_bar, crate::i18n::say("Properties"))
            .clicked()
        {
            st.show_schema_bar = !st.show_schema_bar;
        }
        if ui.button(crate::i18n::say("+ Row")).clicked() {
            let row = DatabaseRow::new(BTreeMap::new());
            ui.data_mut(|data| data.insert_temp(row_page_id(db.id), row.id));
            db.rows.push(row);
            changed = true;
        }
        if !db.row_templates.is_empty() {
            let mut pick = None;
            let mut remove = None;
            ui.menu_button(crate::i18n::say("Row templates"), |ui| {
                for (index, template) in db.row_templates.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button(row_label(template, &db.properties)).clicked() {
                            pick = Some(index);
                        }
                        if ui.small_button("×").tip("Remove template").clicked() {
                            remove = Some(index);
                        }
                    });
                }
            });
            if let Some(index) = pick {
                let mut row = db.row_templates[index].clone();
                row.id = Uuid::new_v4();
                ui.data_mut(|data| data.insert_temp(row_page_id(db.id), row.id));
                db.rows.push(row);
                changed = true;
            }
            if let Some(index) = remove {
                db.row_templates.remove(index);
                changed = true;
            }
        }
    });

    let active_v = db.active_view;
    if st.show_filter_bar {
        changed |= show_filter_sort_bar(ui, db, active_v, st);
    }
    if st.show_schema_bar {
        changed |= show_schema_bar(ui, db, all_dbs, st);
    }

    let row_indices = {
        use std::hash::{Hash, Hasher};
        fn hash_filter_group(
            g: &crate::model::document::FilterGroup,
            h: &mut rustc_hash::FxHasher,
        ) {
            g.any.hash(h);
            g.rules.len().hash(h);
            for f in &g.rules {
                f.prop_id.hash(h);
                std::mem::discriminant(&f.op).hash(h);
                f.value.hash(h);
            }
            g.children.len().hash(h);
            for c in &g.children {
                hash_filter_group(c, h);
            }
        }
        let mut h = rustc_hash::FxHasher::default();
        db.id.hash(&mut h);
        active_v.hash(&mut h);
        db.properties.len().hash(&mut h);
        for p in &db.properties {
            p.id.hash(&mut h);
            p.name.hash(&mut h);
            std::mem::discriminant(&p.kind).hash(&mut h);
            p.formula.hash(&mut h);
            p.relation_target_db.hash(&mut h);
            p.rollup_relation_prop.hash(&mut h);
            p.rollup_target_prop.hash(&mut h);
            std::mem::discriminant(&p.rollup_agg).hash(&mut h);
        }
        db.rows.len().hash(&mut h);
        for r in &db.rows {
            r.id.hash(&mut h);
            r.cells.len().hash(&mut h);
            for (k, c) in &r.cells {
                k.hash(&mut h);
                c.text.hash(&mut h);
                c.number.to_bits().hash(&mut h);
                c.checked.hash(&mut h);
                c.multi.hash(&mut h);
                c.related_rows.hash(&mut h);
            }
        }
        if let Some(v) = db.views.get(active_v) {
            v.match_any_filter.hash(&mut h);
            v.filters.len().hash(&mut h);
            for f in &v.filters {
                f.prop_id.hash(&mut h);
                std::mem::discriminant(&f.op).hash(&mut h);
                f.value.hash(&mut h);
            }
            v.filter_groups.len().hash(&mut h);
            for g in &v.filter_groups {
                hash_filter_group(g, &mut h);
            }
            v.sorts.len().hash(&mut h);
            for s in &v.sorts {
                s.prop_id.hash(&mut h);
                s.ascending.hash(&mut h);
            }
        }
        for other in all_dbs {
            other.id.hash(&mut h);
            other.properties.len().hash(&mut h);
            for op in &other.properties {
                op.id.hash(&mut h);
                op.name.hash(&mut h);
                std::mem::discriminant(&op.kind).hash(&mut h);
            }
            other.rows.len().hash(&mut h);
            for r in &other.rows {
                r.id.hash(&mut h);
                for (k, c) in &r.cells {
                    k.hash(&mut h);
                    c.text.hash(&mut h);
                    c.number.to_bits().hash(&mut h);
                    c.checked.hash(&mut h);
                    c.multi.hash(&mut h);
                    c.related_rows.hash(&mut h);
                }
            }
        }
        let sig = h.finish();
        DB_VIEW_CACHE.with(|c| {
            let mut map = c.borrow_mut();
            if let Some((cs, cached)) = map.get(&(db.id, active_v))
                && *cs == sig
            {
                return std::sync::Arc::clone(cached);
            }
            let built = std::sync::Arc::new(db.filtered_sorted_row_indices(all_dbs, active_v));
            if map.len() >= 32 {
                map.clear();
            }
            map.insert((db.id, active_v), (sig, std::sync::Arc::clone(&built)));
            built
        })
    };
    let Some(view_kind) = db.views.get(active_v).map(|v| v.kind) else {
        return changed;
    };

    let max_h = if compact {
        260.0
    } else {
        ui.available_height().max(260.0)
    };
    Frame::new()
        .fill(card_fill())
        .corner_radius(concentric_radius(12, 4))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt(("db_body", db.id, active_v))
                .max_height(max_h)
                .show(ui, |ui| match view_kind {
                    DatabaseViewKind::Table => changed |= view_table(ui, db, all_dbs, &row_indices),
                    DatabaseViewKind::Board => {
                        changed |= view_board(ui, db, all_dbs, &row_indices, active_v)
                    }
                    DatabaseViewKind::Gallery => {
                        changed |= view_gallery(ui, db, all_dbs, &row_indices)
                    }
                    DatabaseViewKind::Calendar => {
                        changed |= view_calendar(ui, db, all_dbs, &row_indices, st, active_v)
                    }
                    DatabaseViewKind::List => changed |= view_list(ui, db, all_dbs, &row_indices),
                    DatabaseViewKind::Timeline => {
                        changed |= view_timeline(ui, db, all_dbs, &row_indices, active_v)
                    }
                    DatabaseViewKind::Chart => {
                        changed |= view_chart(ui, db, all_dbs, &row_indices, active_v)
                    }
                });
        });

    changed | show_row_page(ui, db, all_dbs)
}

fn row_label<'a>(row: &'a DatabaseRow, properties: &[PropertyDef]) -> &'a str {
    properties
        .first()
        .and_then(|property| row.cells.get(&property.id))
        .map(|cell| cell.text.as_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(crate::i18n::say("Untitled row"))
}

fn row_reaches(rows: &[DatabaseRow], start: Uuid, target: Uuid, dependencies: bool) -> bool {
    let mut pending = vec![start];
    let mut visited = std::collections::HashSet::new();
    while let Some(id) = pending.pop() {
        if id == target {
            return true;
        }
        if visited.insert(id)
            && let Some(row) = rows.iter().find(|row| row.id == id)
        {
            if dependencies {
                pending.extend(&row.dependencies);
            } else {
                pending.extend(row.parent);
            }
        }
    }
    false
}

fn row_page_id(database: Uuid) -> egui::Id {
    egui::Id::unique(("database_row_page", database))
}

fn open_row(ui: &mut Ui, db: &DatabaseSchema, row: usize, label: &str) {
    ui.push_id(db.rows[row].id, |ui| {
        if ui.small_button(label).tip("Open row as page").clicked() {
            ui.data_mut(|data| data.insert_temp(row_page_id(db.id), db.rows[row].id));
        }
    });
}

fn show_row_page(ui: &mut Ui, db: &mut DatabaseSchema, all: &[DatabaseSchema]) -> bool {
    let id = row_page_id(db.id);
    let Some(row_id) = ui.data(|data| data.get_temp::<Uuid>(id)) else {
        return false;
    };
    let Some(index) = db.rows.iter().position(|row| row.id == row_id) else {
        ui.data_mut(|data| data.remove::<Uuid>(id));
        return false;
    };
    let title = db
        .properties
        .first()
        .map(|prop| db.display_cell(all, index, prop))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::i18n::say("Untitled row").into());
    let mut open = true;
    let mut changed = false;
    egui::Window::new(&title)
        .id(id.with("window"))
        .default_width(500.0)
        .collapsible(false)
        .open(&mut open)
        .vscroll(true)
        .show(ui.ctx(), |ui| {
            let (cov, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), egui::Sense::hover());
            ui.painter().rect_filled(
                cov,
                CornerRadius::same(8),
                accent_color().gamma_multiply(0.18),
            );
            ui.add_space(6.0);
            ui.label(RichText::new(&title).size(22.0).strong());
            ui.weak(&db.title);
            ui.add_space(4.0);
            if ui
                .button(crate::i18n::say("Save as row template"))
                .clicked()
            {
                let mut row = db.rows[index].clone();
                row.id = Uuid::new_v4();
                row.parent = None;
                row.dependencies.clear();
                db.row_templates.push(row);
                changed = true;
            }
            let row_id = db.rows[index].id;
            let options: Vec<_> = db
                .rows
                .iter()
                .filter(|row| row.id != row_id)
                .map(|row| (row.id, row_label(row, &db.properties).to_owned()))
                .collect();
            let mut parent = db.rows[index].parent;
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Parent item"));
                let current = options
                    .iter()
                    .find(|(id, _)| Some(*id) == parent)
                    .map_or(crate::i18n::say("None"), |(_, label)| label.as_str());
                egui::ComboBox::from_id_salt(("parent_row", row_id))
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut parent, None, "None");
                        for (id, label) in &options {
                            if !row_reaches(&db.rows, *id, row_id, false) {
                                ui.selectable_value(&mut parent, Some(*id), label);
                            }
                        }
                    });
            });
            if parent != db.rows[index].parent {
                db.rows[index].parent = parent;
                changed = true;
            }
            ui.menu_button(crate::i18n::say("Depends on"), |ui| {
                for (id, label) in &options {
                    let mut linked = db.rows[index].dependencies.contains(id);
                    let allowed = linked || !row_reaches(&db.rows, *id, row_id, true);
                    if ui
                        .add_enabled(allowed, egui::Checkbox::new(&mut linked, label))
                        .changed()
                    {
                        if linked {
                            db.rows[index].dependencies.push(*id);
                        } else {
                            db.rows[index]
                                .dependencies
                                .retain(|dependency| dependency != id);
                        }
                        changed = true;
                    }
                }
            });

            egui::Grid::new(id.with("properties")).show(ui, |ui| {
                for (column, property) in db.properties.iter().enumerate() {
                    ui.label(&property.name);
                    if property.kind == PropertyType::Formula {
                        render_formula(ui, db, index, property);
                    } else if property.kind == PropertyType::Rollup {
                        ui.label(db.display_cell(all, index, property));
                    } else {
                        changed |= edit_cell_widget(
                            ui,
                            &db.properties,
                            all,
                            &mut db.rows[index],
                            column,
                            false,
                        );
                    }
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label(crate::i18n::say("Page content"));
            changed |= ui
                .add(
                    egui::TextEdit::multiline(&mut db.rows[index].body)
                        .id(id.with((row_id, "body")))
                        .desired_rows(10)
                        .desired_width(f32::INFINITY)
                        .hint_text(crate::i18n::say("Write notes for this row…")),
                )
                .changed();
        });
    if !open {
        ui.data_mut(|data| data.remove::<Uuid>(id));
    }
    changed
}

fn view_chart(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all: &[DatabaseSchema],
    rows: &[usize],
    active: usize,
) -> bool {
    let view = &mut db.views[active];
    let previous = (view.group_by, view.chart_value);
    ui.horizontal_wrapped(|ui| {
        for (label, selection, numeric) in [
            (crate::i18n::say("Group by"), &mut view.group_by, false),
            (crate::i18n::say("Measure"), &mut view.chart_value, true),
        ] {
            let default = if numeric {
                crate::i18n::say("Count rows")
            } else {
                crate::i18n::say("Each row")
            };
            let current = db
                .properties
                .iter()
                .find(|prop| Some(prop.id) == *selection);
            egui::ComboBox::from_id_salt((view.id, label))
                .selected_text(current.map_or(default, |prop| &prop.name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(selection, None, default);
                    for prop in db.properties.iter().filter(|prop| {
                        !numeric
                            || matches!(
                                prop.kind,
                                PropertyType::Number | PropertyType::Formula | PropertyType::Rollup
                            )
                    }) {
                        ui.selectable_value(selection, Some(prop.id), &prop.name);
                    }
                });
        }
    });
    let next = (view.group_by, view.chart_value);
    let props = |id| db.properties.iter().find(|prop| Some(prop.id) == id);
    let mut totals =
        crate::engine::knowledge_files::chart_totals(db, all, rows, props(next.0), props(next.1));
    totals.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if totals.is_empty() {
        super::empty::show(
            ui,
            IconKind::Filter,
            crate::i18n::say("Nothing to draw"),
            crate::i18n::say("No row of this view has a value for the chart."),
            None,
        );
    } else {
        let ceiling = totals
            .iter()
            .map(|(_, n)| n.abs())
            .fold(0.0, f64::max)
            .max(f64::EPSILON);
        for (label, value) in totals.iter().take(40) {
            ui.horizontal(|ui| {
                ui.add_sized([120.0, 24.0], egui::Label::new(label).truncate())
                    .tip(label);
                let width = (ui.available_width() - 85.0).clamp(55.0, 380.0);
                let (track, _) =
                    ui.allocate_exact_size(Vec2::new(width, 12.0), egui::Sense::hover());
                let zero = track.center().x;
                let end = zero + track.width() * 0.5 * (value / ceiling) as f32;
                ui.painter().rect_filled(track, 4.0, fill_control());
                let bar = egui::Rect::from_min_max(
                    egui::pos2(zero.min(end), track.top()),
                    egui::pos2(zero.max(end), track.bottom()),
                );
                ui.painter().rect_filled(
                    bar,
                    4.0,
                    if *value < 0.0 {
                        status_warning()
                    } else {
                        accent_color()
                    },
                );
                ui.monospace(if value.fract() == 0.0 {
                    format!("{value:.0}")
                } else {
                    format!("{value:.2}")
                });
            });
        }
        if totals.len() > 40 {
            ui.weak(crate::i18n::fill(
                "Showing 40 of {} groups",
                &[&totals.len()],
            ));
        }
    }
    previous != next
}

fn show_filter_sort_bar(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    active_v: usize,
    st: &mut DatabaseUiState,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(fill_soft())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let view = &mut db.views[active_v];
            ui.horizontal_wrapped(|ui| {
                ui.strong(crate::i18n::say("Filters"));
                changed |= super::widgets::segmented(
                    ui,
                    &mut view.match_any_filter,
                    &[
                        (false, crate::i18n::say("Match all")),
                        (true, crate::i18n::say("Match any")),
                    ],
                );
                let mut rem_f = None;
                for (fi, flt) in view.filters.iter_mut().enumerate() {
                    let pname = db
                        .properties
                        .iter()
                        .find(|p| p.id == flt.prop_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(crate::i18n::say("Prop"));
                    ui.label(format!("{pname} {}", crate::i18n::say(flt.op.label())));
                    if flt.op != FilterOp::IsChecked {
                        changed |= ui
                            .add(crate::ui::theme::line_edit(&mut flt.value).desired_width(80.0))
                            .changed();
                    }
                    if ui.small_button("×").clicked() {
                        rem_f = Some(fi);
                    }
                }
                if let Some(i) = rem_f {
                    view.filters.remove(i);
                    changed = true;
                }
                if let Some(first_p) = db.properties.first() {
                    ui.menu_button(crate::i18n::say("+ Filter"), |ui| {
                        ui.add(
                            crate::ui::theme::line_edit(&mut st.new_filter_val)
                                .hint_text(crate::i18n::say("value…"))
                                .desired_width(110.0),
                        );
                        for p in &db.properties {
                            ui.menu_button(&p.name, |ui| {
                                for op in FilterOp::ALL {
                                    if ui.button(crate::i18n::say(op.label())).clicked() {
                                        view.filters.push(FilterRule {
                                            prop_id: p.id,
                                            op,
                                            value: st.new_filter_val.clone(),
                                        });
                                        changed = true;
                                        ui.close();
                                    }
                                }
                            });
                        }
                        let _ = first_p;
                    });
                }
                ui.menu_button(crate::i18n::say("Filter groups"), |ui| {
                    if ui.button(crate::i18n::say("+ Group")).clicked() {
                        view.filter_groups.push(FilterGroup::default());
                        changed = true;
                    }
                    let mut remove = None;
                    for (index, group) in view.filter_groups.iter_mut().enumerate() {
                        ui.push_id(index, |ui| {
                            changed |= edit_filter_group(ui, group, &db.properties, 0);
                            if ui.small_button(crate::i18n::say("Remove group")).clicked() {
                                remove = Some(index);
                            }
                        });
                    }
                    if let Some(index) = remove {
                        view.filter_groups.remove(index);
                        changed = true;
                    }
                });
                ui.separator();
                ui.strong(crate::i18n::say("Sorts:"));
                let mut rem_s = None;
                for (si, srt) in view.sorts.iter_mut().enumerate() {
                    let pname = db
                        .properties
                        .iter()
                        .find(|p| p.id == srt.prop_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(crate::i18n::say("Prop"));
                    if ui
                        .small_button(format!("{pname} {}", if srt.ascending { "↑" } else { "↓" }))
                        .clicked()
                    {
                        srt.ascending = !srt.ascending;
                        changed = true;
                    }
                    if ui.small_button("×").clicked() {
                        rem_s = Some(si);
                    }
                }
                if let Some(i) = rem_s {
                    view.sorts.remove(i);
                    changed = true;
                }
                ui.menu_button(crate::i18n::say("+ Sort"), |ui| {
                    for p in &db.properties {
                        if ui.button(&p.name).clicked() {
                            view.sorts.push(SortRule {
                                prop_id: p.id,
                                ascending: true,
                            });
                            changed = true;
                            ui.close();
                        }
                    }
                });
            });
        });
    changed
}

fn edit_filter_group(
    ui: &mut Ui,
    group: &mut FilterGroup,
    properties: &[PropertyDef],
    depth: usize,
) -> bool {
    let mut changed =
        super::widgets::segmented(ui, &mut group.any, &[(false, "AND"), (true, "OR")]);
    let mut remove = None;
    for (index, rule) in group.rules.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    properties
                        .iter()
                        .find(|p| p.id == rule.prop_id)
                        .map_or(crate::i18n::say("Property"), |p| &p.name),
                );
                egui::ComboBox::from_id_salt("op")
                    .selected_text(crate::i18n::say(rule.op.label()))
                    .show_ui(ui, |ui| {
                        for op in FilterOp::ALL {
                            changed |= ui
                                .selectable_value(&mut rule.op, op, crate::i18n::say(op.label()))
                                .changed();
                        }
                    });
                if rule.op != FilterOp::IsChecked {
                    changed |= ui.text_edit_singleline(&mut rule.value).changed();
                }
                if ui.small_button("×").clicked() {
                    remove = Some(index);
                }
            })
        });
    }
    if let Some(index) = remove {
        group.rules.remove(index);
        changed = true;
    }
    ui.menu_button(crate::i18n::say("+ Rule"), |ui| {
        for property in properties {
            if ui.button(&property.name).clicked() {
                group.rules.push(FilterRule {
                    prop_id: property.id,
                    op: FilterOp::Eq,
                    value: String::new(),
                });
                changed = true;
            }
        }
    });
    if depth < 5
        && ui
            .small_button(crate::i18n::say("+ Nested group"))
            .clicked()
    {
        group.children.push(FilterGroup::default());
        changed = true;
    }
    let mut remove = None;
    for (index, child) in group.children.iter_mut().enumerate() {
        ui.push_id(("child", index), |ui| {
            ui.indent("nested", |ui| {
                changed |= edit_filter_group(ui, child, properties, depth + 1)
            });
            if ui
                .small_button(crate::i18n::say("Remove nested group"))
                .clicked()
            {
                remove = Some(index);
            }
        });
    }
    if let Some(index) = remove {
        group.children.remove(index);
        changed = true;
    }
    changed
}

fn property_picker<'a>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    selected: &mut Option<Uuid>,
    options: impl Iterator<Item = &'a PropertyDef> + Clone,
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        let current = options
            .clone()
            .find(|property| Some(property.id) == *selected)
            .map_or(crate::i18n::say("Choose property"), |property| {
                &property.name
            });
        egui::ComboBox::from_id_salt(id)
            .selected_text(current)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(selected, None, crate::i18n::say("Default"))
                    .changed();
                for property in options {
                    changed |= ui
                        .selectable_value(selected, Some(property.id), &property.name)
                        .changed();
                }
            });
    });
    changed
}

fn show_schema_bar(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    st: &mut DatabaseUiState,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(fill_soft())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(crate::i18n::say("Add property:"));
                ui.add(
                    crate::ui::theme::line_edit(&mut st.new_prop_name)
                        .hint_text(crate::i18n::say("Column name…"))
                        .desired_width(120.0),
                );
                let kind = st.new_prop_kind.get_or_insert(PropertyType::Text);
                egui::ComboBox::from_id_salt(("new_prop_kind", db.id))
                    .selected_text(crate::i18n::say(kind.label()))
                    .show_ui(ui, |ui| {
                        for k in PropertyType::ALL {
                            ui.selectable_value(kind, k, crate::i18n::say(k.label()));
                        }
                    });
                if ui.button(crate::i18n::say("Add")).clicked() {
                    let name = if st.new_prop_name.trim().is_empty() {
                        crate::i18n::fill("Field {}", &[&(db.properties.len() + 1)])
                    } else {
                        std::mem::take(&mut st.new_prop_name)
                    };
                    let mut p = PropertyDef::new(name, *kind);
                    if matches!(kind, PropertyType::Select | PropertyType::MultiSelect) {
                        p.options = vec![
                            crate::i18n::say("Option A").into(),
                            crate::i18n::say("Option B").into(),
                            crate::i18n::say("Option C").into(),
                        ];
                    }
                    db.properties.push(p);
                    changed = true;
                }
            });
            ui.menu_button(crate::i18n::say("Row button"), |ui| {
                let mut selection = None;
                ui.label(crate::i18n::say("On click"));
                for property in db
                    .properties
                    .iter()
                    .filter(|property| property.kind == PropertyType::Checkbox)
                {
                    let label = crate::i18n::fill("Toggle {}", &[&property.name]);
                    if ui.button(&label).clicked() {
                        selection = Some(RowButton {
                            label,
                            action: RowButtonAction::ToggleCheckbox(property.id),
                        });
                    }
                }
                for template in &db.row_templates {
                    let label =
                        crate::i18n::fill("Create {}", &[&(row_label(template, &db.properties))]);
                    if ui.button(&label).clicked() {
                        selection = Some(RowButton {
                            label,
                            action: RowButtonAction::AddFromTemplate(template.id),
                        });
                    }
                }
                if let Some(button) = selection {
                    db.row_button = Some(button);
                    changed = true;
                }
                if let Some(button) = &mut db.row_button {
                    changed |= ui.text_edit_singleline(&mut button.label).changed();
                    if ui.button(crate::i18n::say("Remove button")).clicked() {
                        db.row_button = None;
                        changed = true;
                    }
                }
            });
            let relations: Vec<_> = db
                .properties
                .iter()
                .filter(|property| property.kind == PropertyType::Relation)
                .cloned()
                .collect();
            for p in &mut db.properties {
                if matches!(
                    p.kind,
                    PropertyType::Formula | PropertyType::Rollup | PropertyType::Relation
                ) {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(format!(
                            "{} ({}):",
                            p.name,
                            crate::i18n::say(p.kind.label())
                        ));
                        match p.kind {
                            PropertyType::Formula => {
                                changed |= ui
                                    .add(
                                        crate::ui::theme::line_edit(&mut p.formula)
                                            .hint_text(crate::i18n::say(
                                                "e.g. round(prop(\"Score\") * 1.15)",
                                            ))
                                            .desired_width(260.0),
                                    )
                                    .changed();
                            }
                            PropertyType::Relation => {
                                let cur = all_dbs
                                    .iter()
                                    .find(|d| Some(d.id) == p.relation_target_db)
                                    .map(|d| d.title.as_str())
                                    .unwrap_or(crate::i18n::say("Pick database"));
                                egui::ComboBox::from_id_salt(("rel_db", p.id))
                                    .selected_text(cur)
                                    .show_ui(ui, |ui| {
                                        for d in all_dbs {
                                            if ui
                                                .selectable_value(
                                                    &mut p.relation_target_db,
                                                    Some(d.id),
                                                    &d.title,
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                            }
                            PropertyType::Rollup => {
                                if property_picker(
                                    ui,
                                    (p.id, "rollup_relation"),
                                    crate::i18n::say("Relation"),
                                    &mut p.rollup_relation_prop,
                                    relations.iter(),
                                ) {
                                    p.rollup_target_prop = None;
                                    changed = true;
                                }
                                egui::ComboBox::from_id_salt(("roll_agg", p.id))
                                    .selected_text(crate::i18n::say(p.rollup_agg.label()))
                                    .show_ui(ui, |ui| {
                                        for a in RollupAgg::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut p.rollup_agg,
                                                    a,
                                                    crate::i18n::say(a.label()),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                                if p.rollup_agg != RollupAgg::Count
                                    && let Some(target) = relations
                                        .iter()
                                        .find(|relation| {
                                            Some(relation.id) == p.rollup_relation_prop
                                        })
                                        .and_then(|relation| {
                                            all_dbs.iter().find(|db| {
                                                Some(db.id) == relation.relation_target_db
                                            })
                                        })
                                {
                                    let kind = if p.rollup_agg == RollupAgg::PercentChecked {
                                        PropertyType::Checkbox
                                    } else {
                                        PropertyType::Number
                                    };
                                    changed |= property_picker(
                                        ui,
                                        (p.id, "rollup_target"),
                                        crate::i18n::say("Property"),
                                        &mut p.rollup_target_prop,
                                        target
                                            .properties
                                            .iter()
                                            .filter(|property| property.kind == kind),
                                    );
                                }
                            }
                            _ => {}
                        }
                    });
                }
            }
        });
    changed
}

fn edit_cell_widget(
    ui: &mut Ui,
    db_props: &[PropertyDef],
    all_dbs: &[DatabaseSchema],
    row: &mut DatabaseRow,
    prop_idx: usize,
    focus: bool,
) -> bool {
    let prop = &db_props[prop_idx];
    let cell = row.cells.entry(prop.id).or_default();
    match prop.kind {
        PropertyType::Checkbox => {
            let response = ui.checkbox(&mut cell.checked, "");
            if focus {
                response.request_focus();
            }
            response.changed()
        }
        PropertyType::Number => {
            let response = ui.add(egui::DragValue::new(&mut cell.number).speed(1.0));
            if focus {
                response.request_focus();
            }
            response.changed()
        }
        PropertyType::Select => {
            let mut ch = false;
            let sel = if cell.text.is_empty() {
                "—"
            } else {
                &cell.text
            };
            egui::ComboBox::from_id_salt(("sel", row.id, prop.id))
                .selected_text(sel)
                .width(105.0)
                .show_ui(ui, |ui| {
                    for opt in &prop.options {
                        if ui
                            .selectable_value(&mut cell.text, opt.clone(), opt)
                            .changed()
                        {
                            ch = true;
                        }
                    }
                });
            ch
        }
        PropertyType::MultiSelect => {
            let mut joined = cell.multi.join(", ");
            if ui
                .add(crate::ui::theme::line_edit(&mut joined).desired_width(110.0))
                .changed()
            {
                cell.multi = joined
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                true
            } else {
                false
            }
        }
        PropertyType::Relation => {
            let mut ch = false;
            if let Some(tdb) = prop
                .relation_target_db
                .and_then(|id| all_dbs.iter().find(|d| d.id == id))
            {
                ui.menu_button(
                    crate::i18n::fill("{} linked", &[&cell.related_rows.len()]),
                    |ui| {
                        for tr in &tdb.rows {
                            let label = tdb
                                .properties
                                .first()
                                .and_then(|tp| tr.cells.get(&tp.id))
                                .map(|c| c.text.clone())
                                .unwrap_or_else(|| crate::i18n::say("Row").into());
                            let mut linked = cell.related_rows.contains(&tr.id);
                            if ui.checkbox(&mut linked, label).changed() {
                                if linked {
                                    cell.related_rows.push(tr.id);
                                } else {
                                    cell.related_rows.retain(|x| *x != tr.id);
                                }
                                ch = true;
                            }
                        }
                    },
                );
            } else {
                ui.weak(crate::i18n::say("Set relation target"));
            }
            ch
        }
        PropertyType::Date => super::nsm::date_field(
            ui,
            egui::Id::unique(("database_date", row.id, prop.id)),
            &prop.name,
            &mut cell.text,
        ),
        PropertyType::Url => {
            let mut ch = ui
                .add(
                    crate::ui::theme::line_edit(&mut cell.text)
                        .hint_text("https://…")
                        .desired_width(110.0),
                )
                .changed();
            if !cell.text.is_empty() && ui.small_button("↗").clicked() {
                let _ = super::cloud_page::safe_open_url(ui.ctx(), &cell.text);
            }
            let _ = &mut ch;
            ch
        }
        PropertyType::Email | PropertyType::Text => {
            let response = ui.add(crate::ui::theme::line_edit(&mut cell.text).desired_width(120.0));
            if focus {
                response.request_focus();
            }
            response.changed()
        }
        PropertyType::Formula | PropertyType::Rollup => false,
    }
}

fn render_formula(ui: &mut Ui, db: &DatabaseSchema, row: usize, property: &PropertyDef) {
    use crate::engine::formula::Value;

    let Some(row_ref) = db.rows.get(row) else {
        return;
    };
    let value = match db.formula_value(&property.formula, row_ref) {
        Ok(value) => value,
        Err(error) => {
            ui.colored_label(status_warning(), error);
            return;
        }
    };
    let mut result = &value;
    let mut tags = Vec::new();
    while let Value::Styled(child, style) = result {
        tags.extend(style.iter().map(String::as_str));
        result = child;
    }
    let mut label = RichText::new(result.display()).color(accent_ink());
    for tag in tags {
        label = match tag {
            "b" => label.strong(),
            "i" => label.italics(),
            "u" => label.underline(),
            "s" => label.strikethrough(),
            "c" => label.monospace(),
            "red" => label.color(egui::Color32::LIGHT_RED),
            "green" => label.color(egui::Color32::LIGHT_GREEN),
            "blue" => label.color(egui::Color32::LIGHT_BLUE),
            "gray" => label.color(text_muted()),
            _ => label,
        };
    }
    if let Value::Link(_, location) = result
        && let Ok(url) = url::Url::parse(location)
        && matches!(url.scheme(), "http" | "https" | "mailto" | "tel")
    {
        if ui.link(label).clicked() {
            let _ = super::cloud_page::safe_open_url(ui.ctx(), location);
        }
    } else {
        ui.label(label);
    }
}

#[derive(Clone, Default)]
struct DataGridUiState {
    filter: String,
    sort_col: Option<(Uuid, bool)>,
    pin_first: bool,
    horizontal_offset: f32,
    col_widths: BTreeMap<Uuid, f32>,
    selected_rows: std::collections::BTreeSet<usize>,
    anchor_row: Option<usize>,
    cursor: (usize, usize),
    cell_anchor: Option<(usize, usize)>,
    editing_cell: Option<(Uuid, Uuid)>,
    visible_rows: std::ops::Range<usize>,
    clipboard_feedback: Option<String>,
}

const GRID_SELECTION_WIDTH: f32 = 32.0;
const GRID_COLUMN_GAP: f32 = 12.0;
const GRID_ACTIONS_WIDTH: f32 = 188.0;

/// Clip scrollable cells at the pinned boundary. Header, body and totals share these positions.
struct GridColumns {
    widths: Vec<f32>,
    starts: Vec<f32>,
    viewport: f32,
    frozen_end: f32,
    offset: f32,
    pin_first: bool,
}
