//! Knowledge databases: saved views (filters, sorts, grouping, hidden properties), relations
//! between databases, and rollups over related rows.
//!
//! Rows stay plain string maps. A row's identity lives under [`ROW_ID`], so links survive sorting,
//! renaming and deletion of other rows. Keys that start with `_` never show as properties.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use chrono::{Duration, Local, NaiveDate};
use rustc_hash::{FxHashMap, FxHasher};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::knowledge_standalone::{BaseViewMode, DbCalcKind, DbPropKind, KnowledgeBase};

pub const ROW_ID: &str = "_id";
pub const ROW_CREATED: &str = "_created";
pub const ROW_EDITED: &str = "_edited";

/// Formulas may read rollups, which may read formulas; this ends any cycle.
const MAX_DEPTH: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DbFilterOp {
    #[default]
    Contains,
    NotContains,
    Is,
    IsNot,
    Greater,
    Less,
    IsEmpty,
    NotEmpty,
}

impl DbFilterOp {
    pub const ALL: [Self; 8] = [
        Self::Contains,
        Self::NotContains,
        Self::Is,
        Self::IsNot,
        Self::Greater,
        Self::Less,
        Self::IsEmpty,
        Self::NotEmpty,
    ];

    /// Dates read better as "after" and "before".
    pub const fn label(self, date: bool) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::NotContains => "does not contain",
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::Greater if date => "is after",
            Self::Greater => "is more than",
            Self::Less if date => "is before",
            Self::Less => "is less than",
            Self::IsEmpty => "is empty",
            Self::NotEmpty => "is not empty",
        }
    }

    pub const fn needs_value(self) -> bool {
        !matches!(self, Self::IsEmpty | Self::NotEmpty)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbFilter {
    pub col: String,
    pub op: DbFilterOp,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbSort {
    pub col: String,
    pub descending: bool,
}

/// One saved view of a database.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DbView {
    pub id: Uuid,
    pub name: String,
    pub mode: BaseViewMode,
    pub filters: Vec<DbFilter>,
    /// Show rows that match any filter, not only rows that match all of them.
    pub match_any: bool,
    /// The first sort decides; later ones break ties.
    pub sorts: Vec<DbSort>,
    /// Property that makes the Board's columns; empty means "Status".
    pub group_by: String,
    /// Date property of the Calendar, and the end in the Timeline; empty means "Due" or the first.
    pub date_by: String,
    /// Where the Timeline's bars start: `None` means "Start", empty means nowhere.
    pub start_by: Option<String>,
    /// Property the Chart adds up; empty counts rows.
    pub measure: String,
    pub hidden: Vec<String>,
}

impl Default for DbView {
    fn default() -> Self {
        Self::new("Table", BaseViewMode::Table)
    }
}

impl DbView {
    pub fn new(name: &str, mode: BaseViewMode) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            mode,
            filters: Vec::new(),
            match_any: false,
            sorts: Vec::new(),
            group_by: String::new(),
            date_by: String::new(),
            start_by: None,
            measure: String::new(),
            hidden: Vec::new(),
        }
    }

    pub fn group_col(&self) -> &str {
        if self.group_by.is_empty() {
            "Status"
        } else {
            &self.group_by
        }
    }
}

/// Where a relation property points.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbRelation {
    pub target: Uuid,
    /// Set on the far side of a relation: list the target's rows that link here through this
    /// property. Such a property is read-only.
    pub via: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbRollup {
    /// Relation property of this database.
    pub relation: String,
    /// Property of the related database.
    pub property: String,
    /// `None` lists the values themselves.
    pub calc: DbCalcKind,
}

/// The row ids stored in a relation cell.
pub fn linked_ids(cell: &str) -> impl Iterator<Item = Uuid> + '_ {
    cell.split(',')
        .filter_map(|s| Uuid::parse_str(s.trim()).ok())
}

pub fn toggle_link(cell: &mut String, id: Uuid) {
    let mut ids: Vec<Uuid> = linked_ids(cell).collect();
    if let Some(at) = ids.iter().position(|x| *x == id) {
        ids.remove(at);
    } else {
        ids.push(id);
    }
    *cell = ids
        .iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(",");
}

/// The entries of a comma-separated cell (multi-select, person).
pub fn list_items(cell: &str) -> impl Iterator<Item = &str> + '_ {
    cell.split(',').map(str::trim).filter(|s| !s.is_empty())
}

pub fn toggle_item(cell: &mut String, item: &str) {
    let mut items: Vec<&str> = list_items(cell).collect();
    if let Some(at) = items.iter().position(|x| x.eq_ignore_ascii_case(item)) {
        items.remove(at);
    } else {
        items.push(item);
    }
    *cell = items.join(", ");
}

pub fn is_checked(v: &str) -> bool {
    ["true", "1", "yes", "done"]
        .iter()
        .any(|t| v.trim().eq_ignore_ascii_case(t))
}

pub fn is_done(v: &str) -> bool {
    is_checked(v)
        || ["complete", "completed"]
            .iter()
            .any(|t| v.trim().eq_ignore_ascii_case(t))
}

fn number(v: &str) -> Option<f64> {
    v.trim()
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
}

fn show_number(n: f64) -> String {
    if (n - n.round()).abs() < 1e-6 {
        format!("{n:.0}")
    } else {
        format!("{n:.2}")
    }
}

/// Reduces `values` to one plain value. Non-numbers are skipped by the arithmetic kinds; `Min` and
/// `Max` compare as text (which orders dates) when nothing is a number.
pub fn aggregate(kind: DbCalcKind, values: &[String]) -> String {
    let filled = || values.iter().filter(|v| !v.trim().is_empty());
    let percent = |n: usize| {
        if values.is_empty() {
            String::new()
        } else {
            format!("{}%", n * 100 / values.len())
        }
    };
    match kind {
        DbCalcKind::Auto | DbCalcKind::None => {
            filled().map(String::as_str).collect::<Vec<_>>().join(", ")
        }
        DbCalcKind::CountAll => values.len().to_string(),
        DbCalcKind::CountValues => filled().count().to_string(),
        DbCalcKind::CountEmpty => (values.len() - filled().count()).to_string(),
        DbCalcKind::PercentNotEmpty => percent(filled().count()),
        DbCalcKind::PercentDone => percent(values.iter().filter(|v| is_done(v)).count()),
        DbCalcKind::Sum
        | DbCalcKind::Average
        | DbCalcKind::Median
        | DbCalcKind::Min
        | DbCalcKind::Max => {
            let mut nums: Vec<f64> = values.iter().filter_map(|v| number(v)).collect();
            if nums.is_empty() {
                return match kind {
                    DbCalcKind::Min => filled().min().cloned().unwrap_or_default(),
                    DbCalcKind::Max => filled().max().cloned().unwrap_or_default(),
                    _ => String::new(),
                };
            }
            nums.sort_by(f64::total_cmp);
            let sum: f64 = nums.iter().sum();
            let mid = nums.len() / 2;
            show_number(match kind {
                DbCalcKind::Sum => sum,
                DbCalcKind::Average => sum / nums.len() as f64,
                DbCalcKind::Median if nums.len().is_multiple_of(2) => {
                    f64::midpoint(nums[mid - 1], nums[mid])
                }
                DbCalcKind::Median => nums[mid],
                DbCalcKind::Min => nums[0],
                _ => nums[nums.len() - 1],
            })
        }
    }
}

type RowIndex = Rc<FxHashMap<Uuid, usize>>;
type ReverseIndex = Rc<FxHashMap<Uuid, Vec<usize>>>;

/// Reads computed cells. It holds the databases other than the one on screen, and indexes related
/// rows once, on first use. Make a new one each frame.
pub struct DbReader<'a> {
    others: [&'a [KnowledgeBase]; 2],
    today: NaiveDate,
    rows: RefCell<FxHashMap<Uuid, RowIndex>>,
    reverse: RefCell<FxHashMap<(Uuid, String), ReverseIndex>>,
}

impl<'a> DbReader<'a> {
    pub fn new(before: &'a [KnowledgeBase], after: &'a [KnowledgeBase], today: NaiveDate) -> Self {
        Self {
            others: [before, after],
            today,
            rows: RefCell::default(),
            reverse: RefCell::default(),
        }
    }

    pub fn others(&self) -> impl Iterator<Item = &'a KnowledgeBase> + use<'a> {
        let [before, after] = self.others;
        before.iter().chain(after)
    }

    /// The database with this id, which may be `base` itself.
    pub fn find<'b>(&self, base: &'b KnowledgeBase, id: Uuid) -> Option<&'b KnowledgeBase>
    where
        'a: 'b,
    {
        if base.id == id {
            Some(base)
        } else {
            self.others().find(|b| b.id == id)
        }
    }

    fn index(&self, db: &KnowledgeBase) -> RowIndex {
        Rc::clone(self.rows.borrow_mut().entry(db.id).or_insert_with(|| {
            Rc::new(
                db.rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, r)| Some((Uuid::parse_str(r.get(ROW_ID)?).ok()?, i)))
                    .collect(),
            )
        }))
    }

    fn reverse_index(&self, db: &KnowledgeBase, col: &str) -> ReverseIndex {
        let key = (db.id, col.to_owned());
        Rc::clone(self.reverse.borrow_mut().entry(key).or_insert_with(|| {
            let mut map: FxHashMap<Uuid, Vec<usize>> = FxHashMap::default();
            for (i, row) in db.rows.iter().enumerate() {
                for id in linked_ids(row.get(col).map_or("", String::as_str)) {
                    map.entry(id).or_default().push(i);
                }
            }
            Rc::new(map)
        }))
    }

    /// Rows a relation cell links to. Links to deleted rows are left out.
    pub fn related<'b>(
        &self,
        base: &'b KnowledgeBase,
        ri: usize,
        col: &str,
    ) -> Option<(&'b KnowledgeBase, Vec<usize>)>
    where
        'a: 'b,
    {
        let rel = base.relations.get(col)?;
        let target = self.find(base, rel.target)?;
        let row = base.rows.get(ri)?;
        let rows = match &rel.via {
            Some(via) => {
                let id = Uuid::parse_str(row.get(ROW_ID)?).ok()?;
                self.reverse_index(target, via)
                    .get(&id)
                    .cloned()
                    .unwrap_or_default()
            }
            None => {
                let index = self.index(target);
                linked_ids(row.get(col).map_or("", String::as_str))
                    .filter_map(|id| index.get(&id).copied())
                    .collect()
            }
        };
        Some((target, rows))
    }

    /// The text a cell shows, with computed properties worked out.
    pub fn cell<'b>(&self, base: &'b KnowledgeBase, ri: usize, col: &str) -> Cow<'b, str>
    where
        'a: 'b,
    {
        self.cell_at(base, ri, col, 0)
    }

    fn cell_at<'b>(&self, base: &'b KnowledgeBase, ri: usize, col: &str, depth: u8) -> Cow<'b, str>
    where
        'a: 'b,
    {
        let Some(row) = base.rows.get(ri) else {
            return Cow::Borrowed("");
        };
        let raw = |key: &str| Cow::Borrowed(row.get(key).map_or("", String::as_str));
        if depth > MAX_DEPTH {
            return Cow::Borrowed("");
        }
        match base.effective_prop_kind(col) {
            DbPropKind::CreatedTime => raw(ROW_CREATED),
            DbPropKind::EditedTime => raw(ROW_EDITED),
            DbPropKind::Formula => match base.col_formulas.get(col) {
                Some(expr) => Cow::Owned(base.eval_formula_with(expr, |name| {
                    self.cell_at(base, ri, name, depth + 1).into_owned()
                })),
                None => Cow::Borrowed(""),
            },
            DbPropKind::Relation => {
                let Some((target, rows)) = self.related(base, ri, col) else {
                    return Cow::Borrowed("");
                };
                let names: Vec<&str> = rows.iter().map(|&r| target.row_title(r)).collect();
                Cow::Owned(names.join(", "))
            }
            DbPropKind::Rollup => {
                let Some(roll) = base.rollups.get(col) else {
                    return Cow::Borrowed("");
                };
                let Some((target, rows)) = self.related(base, ri, &roll.relation) else {
                    return Cow::Borrowed("");
                };
                let values: Vec<String> = rows
                    .iter()
                    .map(|&r| {
                        self.cell_at(target, r, &roll.property, depth + 1)
                            .into_owned()
                    })
                    .collect();
                Cow::Owned(aggregate(roll.calc, &values))
            }
            _ => raw(col),
        }
    }

    fn passes(&self, base: &KnowledgeBase, ri: usize, f: &DbFilter) -> bool {
        let cell = self.cell(base, ri, &f.col);
        let have = cell.trim();
        match f.op {
            DbFilterOp::IsEmpty => return have.is_empty(),
            DbFilterOp::NotEmpty => return !have.is_empty(),
            _ => {}
        }
        let want = self.resolve_day(f.value.trim());
        let want = want.as_ref();
        let has = || have.to_lowercase().contains(want.to_lowercase().as_str());
        let same = || match base.effective_prop_kind(&f.col) {
            DbPropKind::Checkbox => is_checked(have) == is_checked(want),
            DbPropKind::MultiSelect | DbPropKind::Person | DbPropKind::Relation => {
                list_items(have).any(|x| x.eq_ignore_ascii_case(want))
            }
            _ => match (number(have), number(want)) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                _ => have.to_lowercase() == want.to_lowercase(),
            },
        };
        let order = || match (number(have), number(want)) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            _ => have.to_lowercase().cmp(&want.to_lowercase()),
        };
        match f.op {
            DbFilterOp::Contains => has(),
            DbFilterOp::NotContains => !has(),
            DbFilterOp::Is => same(),
            DbFilterOp::IsNot => !same(),
            DbFilterOp::Greater => !have.is_empty() && order().is_gt(),
            DbFilterOp::Less => !have.is_empty() && order().is_lt(),
            DbFilterOp::IsEmpty | DbFilterOp::NotEmpty => true,
        }
    }

    /// `today`, `tomorrow` and `yesterday` keep a saved filter current.
    fn resolve_day<'v>(&self, v: &'v str) -> Cow<'v, str> {
        let shift = match v.to_ascii_lowercase().as_str() {
            "today" => 0,
            "tomorrow" => 1,
            "yesterday" => -1,
            _ => return Cow::Borrowed(v),
        };
        Cow::Owned(
            (self.today + Duration::days(shift))
                .format("%Y-%m-%d")
                .to_string(),
        )
    }

    /// Row numbers the view shows, in order. `search` matches any property.
    pub fn visible_rows(&self, base: &KnowledgeBase, view: &DbView, search: &str) -> Vec<usize> {
        let q = search.trim().to_lowercase();
        // A filter still being filled in, or on a property that is gone, hides nothing.
        let filters: Vec<&DbFilter> = view
            .filters
            .iter()
            .filter(|f| {
                base.columns.contains(&f.col) && (!f.op.needs_value() || !f.value.trim().is_empty())
            })
            .collect();
        let mut rows: Vec<usize> = (0..base.rows.len())
            .filter(|&ri| {
                let kept = filters.is_empty()
                    || if view.match_any {
                        filters.iter().any(|f| self.passes(base, ri, f))
                    } else {
                        filters.iter().all(|f| self.passes(base, ri, f))
                    };
                kept && (q.is_empty()
                    || base
                        .columns
                        .iter()
                        .any(|c| self.cell(base, ri, c).to_lowercase().contains(&q)))
            })
            .collect();
        // Statuses follow the order of the options, not the alphabet.
        let sorts: Vec<(&DbSort, bool)> = view
            .sorts
            .iter()
            .filter(|s| base.columns.contains(&s.col))
            .map(|s| (s, base.effective_prop_kind(&s.col) == DbPropKind::Status))
            .collect();
        if sorts.is_empty() {
            return rows;
        }
        // One key per row and sort, worked out once.
        type Key = (Option<f64>, String);
        let mut keyed: Vec<(usize, Vec<Key>)> = rows
            .drain(..)
            .map(|ri| {
                let keys = sorts
                    .iter()
                    .map(|(s, status)| {
                        let text = self.cell(base, ri, &s.col).trim().to_lowercase();
                        let place = status
                            .then(|| {
                                base.status_options
                                    .iter()
                                    .position(|o| o.to_lowercase() == text)
                            })
                            .flatten()
                            .map(|p| p as f64);
                        (place.or_else(|| number(&text)), text)
                    })
                    .collect();
                (ri, keys)
            })
            .collect();
        keyed.sort_by(|a, b| {
            for (i, (s, _)) in sorts.iter().enumerate() {
                let ((na, ta), (nb, tb)) = (&a.1[i], &b.1[i]);
                // Empty cells stay at the end in both directions.
                let empty = ta.is_empty().cmp(&tb.is_empty());
                if empty.is_ne() {
                    return empty;
                }
                let ord = match (na, nb) {
                    (Some(x), Some(y)) => x.total_cmp(y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => ta.cmp(tb),
                };
                if ord.is_ne() {
                    return if s.descending { ord.reverse() } else { ord };
                }
            }
            std::cmp::Ordering::Equal
        });
        keyed.into_iter().map(|(ri, _)| ri).collect()
    }
}

fn move_key<V>(map: &mut BTreeMap<String, V>, from: &str, to: &str) {
    if let Some(v) = map.remove(from) {
        map.insert(to.to_owned(), v);
    }
}

impl KnowledgeBase {
    pub fn row_title(&self, ri: usize) -> &str {
        self.rows
            .get(ri)
            .and_then(|r| r.get("Name"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled")
    }

    pub fn row_id(&self, ri: usize) -> Option<Uuid> {
        Uuid::parse_str(self.rows.get(ri)?.get(ROW_ID)?).ok()
    }

    fn assign_row_ids(&mut self) {
        for row in &mut self.rows {
            if !row.contains_key(ROW_ID) {
                row.insert(ROW_ID.into(), Uuid::new_v4().to_string());
            }
        }
    }

    /// Gives older databases their first saved view, and every row an id.
    pub fn prepare(&mut self) {
        if self.views.is_empty() {
            let mode = self.view;
            self.views.push(DbView::new(mode.label(), mode));
        }
        if !self.views.iter().any(|v| v.id == self.active_view) {
            self.active_view = self.views[0].id;
        }
        self.assign_row_ids();
        if self.row_marks.is_empty() {
            self.row_marks = self.marks();
        }
        self.assign_unique_ids();
    }

    pub fn active_view_index(&self) -> usize {
        self.views
            .iter()
            .position(|v| v.id == self.active_view)
            .unwrap_or(0)
    }

    fn marks(&self) -> FxHashMap<String, u64> {
        self.rows
            .iter()
            .filter_map(|row| {
                let mut h = FxHasher::default();
                for (k, v) in row
                    .iter()
                    .filter(|(k, v)| !k.starts_with('_') && !v.is_empty())
                {
                    (k, v).hash(&mut h);
                }
                Some((row.get(ROW_ID)?.clone(), h.finish()))
            })
            .collect()
    }

    fn is_date_col(&self, col: &str) -> bool {
        self.columns.iter().any(|c| c == col)
            && matches!(
                self.effective_prop_kind(col),
                DbPropKind::Date | DbPropKind::CreatedTime | DbPropKind::EditedTime
            )
    }

    /// The property the open view takes a row's day from.
    pub fn date_col(&self) -> Option<String> {
        let chosen = self
            .views
            .get(self.active_view_index())
            .map(|v| v.date_by.as_str());
        let first = |kind| {
            self.columns
                .iter()
                .find(|c| self.effective_prop_kind(c) == kind)
        };
        chosen
            .into_iter()
            .chain(["Due"])
            .find(|c| self.is_date_col(c))
            .or_else(|| first(DbPropKind::Date).map(String::as_str))
            .or_else(|| first(DbPropKind::CreatedTime).map(String::as_str))
            .or_else(|| first(DbPropKind::EditedTime).map(String::as_str))
            .map(str::to_owned)
    }

    /// The property a Timeline bar starts at.
    pub fn start_col(&self) -> Option<String> {
        let view = self.views.get(self.active_view_index())?;
        let col = view.start_by.as_deref().unwrap_or("Start");
        self.is_date_col(col).then(|| col.to_owned())
    }

    /// Counts the rows as they are now as saved.
    pub fn forget_marks(&mut self) {
        self.row_marks = self.marks();
    }

    /// Records when rows were created and edited. Call after a change.
    pub fn stamp_changes(&mut self) {
        let now = Local::now().format("%Y-%m-%d %H:%M").to_string();
        self.assign_row_ids();
        let marks = self.marks();
        for row in &mut self.rows {
            let Some(id) = row.get(ROW_ID) else { continue };
            let old = self.row_marks.get(id).copied();
            if old == marks.get(id).copied() {
                continue;
            }
            if old.is_none() {
                row.entry(ROW_CREATED.into()).or_insert_with(|| now.clone());
            }
            row.insert(ROW_EDITED.into(), now.clone());
        }
        self.row_marks = marks;
    }

    /// Distinct entries already used in a property, in first-use order.
    pub fn used_options(&self, col: &str) -> Vec<String> {
        let list = matches!(
            self.effective_prop_kind(col),
            DbPropKind::MultiSelect | DbPropKind::Person
        );
        let mut out: Vec<String> = Vec::new();
        for cell in self.rows.iter().filter_map(|r| r.get(col)) {
            let mut add = |s: &str| {
                if !s.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
                    out.push(s.to_owned());
                }
            };
            if list {
                list_items(cell).for_each(&mut add);
            } else {
                add(cell.trim());
            }
        }
        out
    }

    /// Renames a property everywhere this database uses it. "Name" is fixed.
    pub fn rename_property(&mut self, from: &str, to: &str) -> bool {
        let to = to.trim();
        if from == "Name"
            || to.is_empty()
            || to.starts_with('_')
            || self.columns.iter().any(|c| c == to)
        {
            return false;
        }
        let Some(at) = self.columns.iter().position(|c| c == from) else {
            return false;
        };
        // Kept explicitly: a renamed "Due" would lose the type its name implied.
        let kind = self.effective_prop_kind(from);
        self.columns[at] = to.to_owned();
        self.prop_types.remove(from);
        self.prop_types.insert(to.to_owned(), kind);
        for row in &mut self.rows {
            move_key(row, from, to);
        }
        move_key(&mut self.col_calcs, from, to);
        move_key(&mut self.col_formulas, from, to);
        move_key(&mut self.relations, from, to);
        move_key(&mut self.rollups, from, to);
        for expr in self.col_formulas.values_mut() {
            *expr = expr.replace(&format!("{{{from}}}"), &format!("{{{to}}}"));
        }
        let own = self.id;
        for rel in self.relations.values_mut().filter(|r| r.target == own) {
            if rel.via.as_deref() == Some(from) {
                rel.via = Some(to.to_owned());
            }
        }
        for roll in self.rollups.values_mut() {
            if roll.relation == from {
                roll.relation = to.to_owned();
            }
        }
        for view in &mut self.views {
            let names = view
                .filters
                .iter_mut()
                .map(|f| &mut f.col)
                .chain(view.sorts.iter_mut().map(|s| &mut s.col))
                .chain(view.hidden.iter_mut())
                .chain([&mut view.group_by, &mut view.date_by, &mut view.measure])
                .chain(view.start_by.iter_mut());
            for name in names.filter(|n| *n == from) {
                *name = to.to_owned();
            }
        }
        true
    }

    pub fn delete_property(&mut self, col: &str) -> bool {
        if col == "Name" || !self.columns.iter().any(|c| c == col) {
            return false;
        }
        self.columns.retain(|c| c != col);
        self.prop_types.remove(col);
        self.col_calcs.remove(col);
        self.col_formulas.remove(col);
        self.relations.remove(col);
        self.rollups.remove(col);
        for row in &mut self.rows {
            row.remove(col);
        }
        for view in &mut self.views {
            view.filters.retain(|f| f.col != col);
            view.sorts.retain(|s| s.col != col);
            view.hidden.retain(|h| h != col);
            for by in [&mut view.group_by, &mut view.date_by, &mut view.measure] {
                if by == col {
                    by.clear();
                }
            }
            view.start_by.take_if(|c| c == col);
        }
        true
    }

    /// Moves a property one place left or right. "Name" stays where it is.
    pub fn move_property(&mut self, col: &str, right: bool) -> bool {
        let Some(at) = self.columns.iter().position(|c| c == col) else {
            return false;
        };
        let to = if right { at + 1 } else { at.wrapping_sub(1) };
        if to >= self.columns.len() || self.columns[at] == "Name" || self.columns[to] == "Name" {
            return false;
        }
        self.columns.swap(at, to);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 22).unwrap()
    }

    fn db(name: &str, cols: &[(&str, DbPropKind)], rows: &[&[&str]]) -> KnowledgeBase {
        let mut b = KnowledgeBase {
            name: name.into(),
            columns: cols.iter().map(|c| c.0.to_owned()).collect(),
            prop_types: cols.iter().map(|c| (c.0.to_owned(), c.1)).collect(),
            rows: rows
                .iter()
                .map(|r| {
                    cols.iter()
                        .zip(*r)
                        .map(|(c, v)| (c.0.to_owned(), (*v).to_owned()))
                        .collect()
                })
                .collect(),
            ..Default::default()
        };
        b.prepare();
        b
    }

    /// Two projects; "Alpha" links to two of the three tasks.
    fn linked() -> (KnowledgeBase, KnowledgeBase) {
        let mut tasks = db(
            "Tasks",
            &[
                ("Name", DbPropKind::Text),
                ("Hours", DbPropKind::Number),
                ("Status", DbPropKind::Status),
            ],
            &[
                &["Read", "2", "Done"],
                &["Write", "3.5", "Planned"],
                &["Rest", "8", "Done"],
            ],
        );
        let mut projects = db(
            "Projects",
            &[
                ("Name", DbPropKind::Text),
                ("Tasks", DbPropKind::Relation),
                ("Total", DbPropKind::Rollup),
                ("Double", DbPropKind::Formula),
            ],
            &[&["Alpha"], &["Beta"]],
        );
        let mut cell = String::new();
        toggle_link(&mut cell, tasks.row_id(0).unwrap());
        toggle_link(&mut cell, tasks.row_id(1).unwrap());
        projects.rows[0].insert("Tasks".into(), cell);
        projects.relations.insert(
            "Tasks".into(),
            DbRelation {
                target: tasks.id,
                via: None,
            },
        );
        projects.rollups.insert(
            "Total".into(),
            DbRollup {
                relation: "Tasks".into(),
                property: "Hours".into(),
                calc: DbCalcKind::Sum,
            },
        );
        projects
            .col_formulas
            .insert("Double".into(), "{Total} * 2".into());
        tasks.columns.push("Project".into());
        tasks
            .prop_types
            .insert("Project".into(), DbPropKind::Relation);
        tasks.relations.insert(
            "Project".into(),
            DbRelation {
                target: projects.id,
                via: Some("Tasks".into()),
            },
        );
        (projects, tasks)
    }

    #[test]
    fn relations_rollups_and_formulas_chain() {
        let (projects, tasks) = linked();
        let others = [tasks];
        let r = DbReader::new(&others, &[], day());
        assert_eq!(r.cell(&projects, 0, "Tasks"), "Read, Write");
        assert_eq!(r.cell(&projects, 0, "Total"), "5.50");
        assert_eq!(r.cell(&projects, 0, "Double"), "11");
        assert_eq!(r.cell(&projects, 1, "Tasks"), "");
        assert_eq!(r.cell(&projects, 1, "Total"), "");
    }

    #[test]
    fn far_side_lists_rows_that_link_here() {
        let (projects, tasks) = linked();
        let others = [projects];
        let r = DbReader::new(&[], &others, day());
        assert_eq!(r.cell(&tasks, 0, "Project"), "Alpha");
        assert_eq!(r.cell(&tasks, 2, "Project"), "");
    }

    #[test]
    fn deleted_rows_and_databases_leave_no_ghosts() {
        let (projects, mut tasks) = linked();
        tasks.rows.remove(0);
        let others = [tasks];
        let r = DbReader::new(&others, &[], day());
        assert_eq!(r.cell(&projects, 0, "Tasks"), "Write");
        let alone = DbReader::new(&[], &[], day());
        assert_eq!(alone.cell(&projects, 0, "Tasks"), "");
        assert_eq!(alone.cell(&projects, 0, "Total"), "");
    }

    #[test]
    fn self_referring_rollups_and_formulas_end() {
        let (mut projects, _) = linked();
        projects.relations.get_mut("Tasks").unwrap().target = projects.id;
        let own = projects.row_id(0).unwrap().to_string();
        projects.rows[0].insert("Tasks".into(), own);
        projects.rollups.get_mut("Total").unwrap().property = "Double".into();
        let r = DbReader::new(&[], &[], day());
        assert_eq!(r.cell(&projects, 0, "Tasks"), "Alpha");
        let _ = r.cell(&projects, 0, "Double");
    }

    #[test]
    fn filters_combine_and_follow_today() {
        let b = db(
            "T",
            &[
                ("Name", DbPropKind::Text),
                ("Due", DbPropKind::Date),
                ("Hours", DbPropKind::Number),
                ("Tags", DbPropKind::MultiSelect),
                ("Ok", DbPropKind::Checkbox),
            ],
            &[
                &["a", "2026-12-20", "10", "red, blue", "true"],
                &["b", "2026-12-25", "9", "blue", "false"],
                &["c", "", "", "", ""],
            ],
        );
        let r = DbReader::new(&[], &[], day());
        let f = |col: &str, op, value: &str| DbFilter {
            col: col.into(),
            op,
            value: value.into(),
        };
        let run = |filters: Vec<DbFilter>, match_any| {
            let v = DbView {
                filters,
                match_any,
                ..Default::default()
            };
            r.visible_rows(&b, &v, "")
        };
        assert_eq!(run(vec![f("Due", DbFilterOp::Less, "today")], false), [0]);
        assert_eq!(run(vec![f("Hours", DbFilterOp::Greater, "9")], false), [0]);
        assert_eq!(run(vec![f("Tags", DbFilterOp::Is, "red")], false), [0]);
        assert_eq!(run(vec![f("Ok", DbFilterOp::Is, "false")], false), [1, 2]);
        assert_eq!(run(vec![f("Due", DbFilterOp::IsEmpty, "")], false), [2]);
        let two = vec![
            f("Hours", DbFilterOp::Is, "9"),
            f("Tags", DbFilterOp::Contains, "red"),
        ];
        assert!(run(two.clone(), false).is_empty());
        assert_eq!(run(two, true), [0, 1]);
        // Half-written filters, and filters on a property that is gone, hide nothing.
        assert_eq!(run(vec![f("Hours", DbFilterOp::Is, " ")], true).len(), 3);
        assert_eq!(run(vec![f("Gone", DbFilterOp::Is, "x")], false).len(), 3);
        assert_eq!(r.visible_rows(&b, &DbView::default(), "BLUE"), [0, 1]);
    }

    #[test]
    fn sorts_break_ties_and_keep_empty_cells_last() {
        let b = db(
            "T",
            &[
                ("Name", DbPropKind::Text),
                ("Status", DbPropKind::Status),
                ("Hours", DbPropKind::Number),
            ],
            &[
                &["a", "Done", "2"],
                &["b", "Planned", "10"],
                &["c", "Planned", "9"],
                &["d", "Planned", ""],
            ],
        );
        let r = DbReader::new(&[], &[], day());
        let sort = |col: &str, descending| DbSort {
            col: col.into(),
            descending,
        };
        let v = DbView {
            sorts: vec![sort("Status", false), sort("Hours", true)],
            ..Default::default()
        };
        assert_eq!(r.visible_rows(&b, &v, ""), [1, 2, 3, 0]);
        let v = DbView {
            sorts: vec![sort("Hours", false)],
            ..Default::default()
        };
        assert_eq!(r.visible_rows(&b, &v, ""), [0, 2, 1, 3]);
    }

    #[test]
    fn renaming_a_property_updates_every_use() {
        let (mut p, _) = linked();
        p.views[0].sorts.push(DbSort {
            col: "Total".into(),
            descending: true,
        });
        assert!(p.rename_property("Total", "Hours total"));
        assert!(p.rename_property("Tasks", "Work"));
        assert_eq!(p.col_formulas["Double"], "{Hours total} * 2");
        assert_eq!(p.rollups["Hours total"].relation, "Work");
        assert_eq!(p.views[0].sorts[0].col, "Hours total");
        assert!(!p.rename_property("Name", "Title"));
        assert!(!p.rename_property("Work", "Double"));
        assert!(p.delete_property("Hours total"));
        assert!(p.views[0].sorts.is_empty() && !p.delete_property("Name"));
    }

    #[test]
    fn edits_are_stamped_on_the_changed_row_only() {
        let (mut p, _) = linked();
        p.stamp_changes();
        p.rows[0].remove(ROW_EDITED);
        p.rows[0].insert("Name".into(), "Gamma".into());
        p.rows.push(BTreeMap::from([("Name".into(), "New".into())]));
        p.stamp_changes();
        assert!(p.rows[0].contains_key(ROW_EDITED) && !p.rows[0].contains_key(ROW_CREATED));
        assert!(!p.rows[1].contains_key(ROW_EDITED));
        assert!(p.rows[2].contains_key(ROW_CREATED));
    }

    #[test]
    fn older_files_gain_a_view_and_keep_their_layout() {
        let (mut p, _) = linked();
        p.view = BaseViewMode::Gallery;
        let mut json = serde_json::to_value(&p).unwrap();
        for key in ["views", "active_view", "relations", "rollups"] {
            json.as_object_mut().unwrap().remove(key);
        }
        let mut old: KnowledgeBase = serde_json::from_value(json).unwrap();
        old.prepare();
        assert_eq!(old.views.len(), 1);
        assert_eq!(old.views[0].mode, BaseViewMode::Gallery);
        assert_eq!(old.active_view, old.views[0].id);
    }

    #[test]
    fn aggregates_order_dates_as_text() {
        let v = ["2026-12-05".to_owned(), "2026-11-30".into(), String::new()];
        assert_eq!(aggregate(DbCalcKind::Max, &v), "2026-12-05");
        assert_eq!(aggregate(DbCalcKind::Min, &v), "2026-11-30");
        assert_eq!(aggregate(DbCalcKind::CountEmpty, &v), "1");
        assert_eq!(aggregate(DbCalcKind::PercentNotEmpty, &v), "66%");
        assert_eq!(aggregate(DbCalcKind::Sum, &[]), "");
    }
}
