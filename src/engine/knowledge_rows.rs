//! Databases whose rows are pages: every page with a tag, or every page under another page. The
//! same pages can stand in any number of databases and views without being moved. An edit in a row
//! changes the page and the other way round.

use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDate, Utc};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::knowledge_db::{DbFilterOp, DbView, ROW_CREATED, ROW_EDITED, ROW_ID};
use super::knowledge_inline::note_tags;
use super::knowledge_standalone::{
    BaseViewMode, DbPropKind, KnowledgeBase, KnowledgeNote, KnowledgeSpace,
};

/// The page a row stands for.
pub const ROW_PAGE: &str = "_page_id";
/// The property that holds a page's tags.
pub const TAGS: &str = "Tags";

type Row = BTreeMap<String, String>;

/// Which pages a database shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageSource {
    /// Pages with this tag or a tag below it, in the page's tags or typed in its text.
    Tag(String),
    /// The pages inside this page.
    Under(Uuid),
}

/// What the last pass saw.
#[derive(Clone, Debug, Default)]
pub struct RowsState {
    /// The tags of each page in lower case, kept until the page changes.
    tags: FxHashMap<Uuid, (DateTime<Utc>, usize, Vec<String>)>,
    /// Pages whose title was changed in a row, with the title that links still use.
    pub renamed: BTreeMap<Uuid, String>,
    /// Set after the first pass since the app opened.
    pub started: bool,
}

fn is_own(key: &str) -> bool {
    !key.starts_with('_')
}

fn has_tag(tags: &[String], want: &str) -> bool {
    tags.iter().any(|t| {
        t.strip_prefix(want)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// The name of a database for a tag: "book/classic" makes "Classic".
pub fn tag_title(tag: &str) -> String {
    let mut c = tag.rsplit('/').next().unwrap_or(tag).chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn split_list(cell: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in cell.split(',') {
        let t = t.trim().trim_start_matches('#');
        if !t.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_owned());
        }
    }
    out
}

/// The kind that suits all the values of a property.
pub fn guess_kind<'a>(name: &str, values: impl Iterator<Item = &'a str> + Clone) -> DbPropKind {
    let mut filled = values.map(str::trim).filter(|v| !v.is_empty()).peekable();
    let low = name.to_lowercase();
    if low == "status" || low == "state" {
        return DbPropKind::Status;
    }
    if filled.peek().is_none() {
        return DbPropKind::Text;
    }
    let all = |test: fn(&str) -> bool| filled.clone().all(test);
    if all(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok()) {
        DbPropKind::Date
    } else if all(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "true" | "false" | "yes" | "no"
        )
    }) {
        DbPropKind::Checkbox
    } else if all(|v| v.parse::<f64>().is_ok()) {
        DbPropKind::Number
    } else if all(|v| v.starts_with("http://") || v.starts_with("https://")) {
        DbPropKind::Url
    } else if matches!(low.as_str(), "priority" | "category" | "type") {
        DbPropKind::Select
    } else {
        DbPropKind::Text
    }
}

/// The cells a page fills in. `titles` turns `[[Title]]` in a relation into the page it means.
fn row_of(note: &KnowledgeNote, base: &KnowledgeBase, titles: &FxHashMap<String, Uuid>) -> Row {
    let mut row = Row::new();
    row.insert("Name".into(), note.title.clone());
    if !note.tags.is_empty() {
        row.insert(TAGS.into(), note.tags.join(", "));
    }
    for (k, v) in &note.properties {
        if !is_own(k) || k == "Name" || k == TAGS || k == "aliases" {
            continue;
        }
        let v = if base.relations.contains_key(k) {
            links_to_ids(v, titles)
        } else {
            v.clone()
        };
        if !v.is_empty() {
            row.insert(k.clone(), v);
        }
    }
    row
}

fn links_to_ids(cell: &str, titles: &FxHashMap<String, Uuid>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut rest = cell;
    while let Some(a) = rest.find("[[") {
        let Some(b) = rest[a..].find("]]") else { break };
        if let Some(id) = titles.get(&rest[a + 2..a + b].trim().to_lowercase()) {
            out.push(id.to_string());
        }
        rest = &rest[a + b + 2..];
    }
    // Rows that are not pages have no title to link to.
    let ids = cell.split(',').map(str::trim);
    out.extend(
        ids.filter(|s| Uuid::parse_str(s).is_ok())
            .map(str::to_owned),
    );
    out.join(",")
}

fn ids_to_links(cell: &str, names: &FxHashMap<Uuid, String>) -> String {
    let parts = cell.split(',').map(str::trim).filter(|s| !s.is_empty());
    let name = |s: &str| {
        let title = names.get(&Uuid::parse_str(s).ok()?)?;
        Some(format!("[[{title}]]"))
    };
    parts
        .map(|s| name(s).unwrap_or_else(|| s.to_owned()))
        .collect::<Vec<_>>()
        .join(", ")
}

impl KnowledgeBase {
    /// A database of pages, with the views people switch between.
    pub fn of_pages(name: &str, source: PageSource) -> Self {
        let mut base = Self::empty(name);
        let tag = matches!(source, PageSource::Tag(_));
        base.pages = Some(source);
        base.columns = ["Name", "Status", "Due"].map(str::to_owned).to_vec();
        if tag {
            base.columns.push(TAGS.into());
        }
        base.prop_types = [
            ("Status", DbPropKind::Status),
            ("Due", DbPropKind::Date),
            (TAGS, DbPropKind::MultiSelect),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .into();
        base.views = [
            BaseViewMode::Table,
            BaseViewMode::Board,
            BaseViewMode::Calendar,
            BaseViewMode::Gallery,
        ]
        .map(|mode| DbView::new(mode.label(), mode))
        .to_vec();
        base.active_view = base.views[0].id;
        base
    }

    /// The database as a `.base` file, which Obsidian opens. `at` is where each page's file is.
    pub fn obsidian_base(&self, at: &FxHashMap<Uuid, String>) -> String {
        use serde_yaml::{Mapping, Value};
        let quoted = |s: &str| format!("\"{}\"", s.replace(['"', '\\'], ""));
        let filter = match &self.pages {
            Some(PageSource::Tag(t)) => format!("file.hasTag({})", quoted(t)),
            Some(PageSource::Under(p)) => {
                let file = at.get(p).map_or("", String::as_str);
                format!("file.inFolder({})", quoted(file.trim_end_matches(".md")))
            }
            None => String::new(),
        };
        let id = |col: &str| match col {
            "Name" => "file.name".to_owned(),
            TAGS => "file.tags".to_owned(),
            c if c.chars().all(|c| c.is_alphanumeric() || c == '_') => format!("note.{c}"),
            c => format!("note[{}]", quoted(c)),
        };
        let pair = |a: &str, x: &str, b: &str, y: &str| {
            Value::Mapping(Mapping::from_iter([
                (Value::from(a), Value::from(x)),
                (Value::from(b), Value::from(y)),
            ]))
        };
        let views = self.views.iter().map(|v| {
            let cards = matches!(v.mode, BaseViewMode::Gallery);
            let mut out = Mapping::new();
            out.insert("type".into(), if cards { "cards" } else { "table" }.into());
            out.insert("name".into(), v.name.as_str().into());
            if v.mode == BaseViewMode::Board {
                let by = pair("property", &id(v.group_col()), "direction", "ASC");
                out.insert("groupBy".into(), by);
            }
            let shown = self.columns.iter().filter(|c| !v.hidden.contains(c));
            let order = shown.map(|c| Value::from(id(c))).collect();
            out.insert("order".into(), Value::Sequence(order));
            let rules = v
                .filters
                .iter()
                .filter(|f| !f.op.needs_value() || !f.value.is_empty());
            let rules: Vec<Value> = rules
                .map(|f| {
                    let (c, x) = (id(&f.col), quoted(&f.value));
                    Value::from(match f.op {
                        DbFilterOp::Contains => format!("{c}.contains({x})"),
                        DbFilterOp::NotContains => format!("!{c}.contains({x})"),
                        DbFilterOp::Is => format!("{c} == {x}"),
                        DbFilterOp::IsNot => format!("{c} != {x}"),
                        DbFilterOp::Greater => format!("{c} > {x}"),
                        DbFilterOp::Less => format!("{c} < {x}"),
                        DbFilterOp::IsEmpty => format!("{c}.isEmpty()"),
                        DbFilterOp::NotEmpty => format!("!{c}.isEmpty()"),
                    })
                })
                .collect();
            if !rules.is_empty() {
                let how = if v.match_any { "or" } else { "and" };
                let rules = Mapping::from_iter([(Value::from(how), Value::Sequence(rules))]);
                out.insert("filters".into(), Value::Mapping(rules));
            }
            if !v.sorts.is_empty() {
                let sort = v.sorts.iter().map(|s| {
                    pair(
                        "property",
                        &id(&s.col),
                        "direction",
                        if s.descending { "DESC" } else { "ASC" },
                    )
                });
                out.insert("sort".into(), Value::Sequence(sort.collect()));
            }
            Value::Mapping(out)
        });
        let views = Value::Sequence(views.collect());
        let all = Mapping::from_iter([(
            Value::from("and"),
            Value::Sequence(vec![Value::from(filter)]),
        )]);
        let mut file = Mapping::new();
        file.insert("filters".into(), Value::Mapping(all));
        file.insert("views".into(), views);
        serde_yaml::to_string(&file).unwrap_or_default()
    }

    /// Adds the properties that pages have and the database does not know yet.
    fn adopt_properties(&mut self) {
        let mut new: FxHashMap<String, Vec<&str>> = FxHashMap::default();
        for row in &self.rows {
            for (k, v) in row.iter().filter(|(k, _)| is_own(k)) {
                if !self.columns.contains(k) {
                    new.entry(k.clone()).or_default().push(v);
                }
            }
        }
        let mut found: Vec<(String, DbPropKind)> = new
            .iter()
            .map(|(k, vs)| (k.clone(), guess_kind(k, vs.iter().copied())))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, kind) in found {
            self.columns.push(name.clone());
            self.prop_types.entry(name).or_insert(kind);
        }
        for col in self.columns.clone() {
            if self.effective_prop_kind(&col) == DbPropKind::Status {
                for used in self.used_options(&col) {
                    if !self
                        .status_options
                        .iter()
                        .any(|o| o.eq_ignore_ascii_case(&used))
                    {
                        self.status_options.push(used);
                    }
                }
            }
        }
    }
}

fn blank(title: &str) -> KnowledgeNote {
    let mut n = KnowledgeNote {
        title: title.to_owned(),
        ..KnowledgeNote::default()
    };
    n.ensure_blocks();
    n
}

/// What a row changed on its page since the last pass.
struct Edit {
    page: Uuid,
    cells: Vec<(String, Option<String>)>,
}

impl KnowledgeSpace {
    /// Brings rows and their pages together. The page of a deleted row goes to the Trash.
    pub fn sync_rows(&mut self) {
        self.rows_state.started = true;
        for bi in 0..self.bases.len() {
            let linked = |b: &KnowledgeBase| b.rows.iter().any(|r| r.contains_key(ROW_PAGE));
            if self.bases[bi].pages.is_some() || linked(&self.bases[bi]) {
                self.sync_base(bi);
            }
        }
    }

    fn sync_base(&mut self, bi: usize) {
        let related = !self.bases[bi].relations.is_empty();
        let mut names: FxHashMap<Uuid, String> = FxHashMap::default();
        if related {
            let live = self.notes.iter().filter(|n| !n.trashed);
            names.extend(live.map(|n| (n.id, n.title.clone())));
        }
        let titles: FxHashMap<String, Uuid> = names
            .iter()
            .map(|(id, t)| (t.trim().to_lowercase(), *id))
            .collect();
        let at: FxHashMap<Uuid, usize> = self
            .notes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id, i))
            .collect();

        // What was done to the rows.
        let base = &mut self.bases[bi];
        let source = base.pages.clone();
        let mut edits: Vec<Edit> = Vec::new();
        let mut present: FxHashSet<Uuid> = FxHashSet::default();
        for row in &mut base.rows {
            let page = row.get(ROW_PAGE).and_then(|p| Uuid::parse_str(p).ok());
            let Some(page) = page else {
                if source.is_some() {
                    let id = Uuid::new_v4();
                    row.insert(ROW_PAGE.into(), id.to_string());
                    row.insert(ROW_ID.into(), id.to_string());
                    let own = row.iter().filter(|(k, _)| is_own(k));
                    let cells = own.map(|(k, v)| (k.clone(), Some(v.clone()))).collect();
                    edits.push(Edit { page: id, cells });
                    present.insert(id);
                }
                continue;
            };
            present.insert(page);
            let Some(seen) = base.seen.get(&page) else {
                // First look since the app opened: a row of its own has the say over its page.
                if source.is_none() {
                    let own = row.iter().filter(|(k, v)| is_own(k) && !v.is_empty());
                    let cells = own.map(|(k, v)| (k.clone(), Some(v.clone()))).collect();
                    edits.push(Edit { page, cells });
                }
                continue;
            };
            let keys = row
                .keys()
                .chain(seen.keys().filter(|k| !row.contains_key(*k)));
            let cells: Vec<_> = keys
                .filter(|k| is_own(k))
                .filter(|k| {
                    let now = row.get(*k).map_or("", String::as_str);
                    now != seen.get(*k).map_or("", String::as_str)
                })
                .map(|k| (k.clone(), row.get(k).cloned()))
                .collect();
            if !cells.is_empty() {
                edits.push(Edit { page, cells });
            }
        }
        let gone: Vec<Uuid> = if source.is_some() {
            let known = base.seen.keys().copied();
            known.filter(|id| !present.contains(id)).collect()
        } else {
            Vec::new()
        };
        let relations: FxHashSet<String> = base.relations.keys().cloned().collect();

        // The same for the pages.
        let now = Utc::now();
        for edit in edits {
            let note = match at.get(&edit.page) {
                Some(&i) => &mut self.notes[i],
                None => {
                    // A row that just lost its page, not one that is new.
                    if source.is_none() || self.bases[bi].seen.contains_key(&edit.page) {
                        continue;
                    }
                    let mut n = blank("");
                    n.id = edit.page;
                    match &source {
                        Some(PageSource::Tag(t)) => n.tags.push(t.clone()),
                        Some(PageSource::Under(p)) => {
                            n.parent_id = Some(*p);
                            if let Some(&i) = at.get(p) {
                                n.folder.clone_from(&self.notes[i].folder);
                            }
                        }
                        None => {}
                    }
                    self.notes.push(n.into());
                    let last = self.notes.len() - 1;
                    &mut self.notes[last]
                }
            };
            let mut changed = false;
            for (key, value) in edit.cells {
                let value = value.unwrap_or_default();
                match key.as_str() {
                    "Name" => {
                        if note.title != value {
                            let old = std::mem::replace(&mut note.title, value);
                            if !old.trim().is_empty() {
                                self.rows_state.renamed.entry(note.id).or_insert(old);
                            }
                            changed = true;
                        }
                    }
                    TAGS => {
                        let mut list = split_list(&value);
                        // A new row belongs to this database even when its tags were left empty.
                        if note.created_at >= now
                            && let Some(PageSource::Tag(t)) = &source
                            && !has_tag(
                                &list.iter().map(|x| x.to_lowercase()).collect::<Vec<_>>(),
                                &t.to_lowercase(),
                            )
                        {
                            list.insert(0, t.clone());
                        }
                        if note.tags != list {
                            note.tags = list;
                            changed = true;
                        }
                    }
                    _ => {
                        let value = if relations.contains(&key) {
                            ids_to_links(&value, &names)
                        } else {
                            value
                        };
                        if value.trim().is_empty() {
                            changed |= note.properties.remove(&key).is_some();
                        } else if note.properties.get(&key) != Some(&value) {
                            note.properties.insert(key, value);
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                note.updated_at = now;
                self.dirty = true;
            }
        }
        for id in gone {
            if let Some(&i) = at.get(&id)
                && !self.notes[i].trashed
                && self.shows(source.as_ref(), i)
            {
                self.trash_page(id);
            }
        }

        // Then the rows as the pages now have them.
        let mut old: FxHashMap<Uuid, (usize, Row)> = FxHashMap::default();
        let mut rows: Vec<Row> = Vec::with_capacity(self.bases[bi].rows.len());
        if source.is_some() {
            for (i, row) in std::mem::take(&mut self.bases[bi].rows)
                .into_iter()
                .enumerate()
            {
                if let Some(id) = row.get(ROW_PAGE).and_then(|p| Uuid::parse_str(p).ok()) {
                    old.insert(id, (i, row));
                }
            }
            let shown: Vec<usize> = (0..self.notes.len())
                .filter(|&i| self.shows(source.as_ref(), i))
                .collect();
            let base = &self.bases[bi];
            let mut placed: Vec<(usize, Row)> = Vec::with_capacity(shown.len());
            for i in shown {
                let n = &self.notes[i];
                let mut row = row_of(n, base, &titles);
                row.insert(ROW_ID.into(), n.id.to_string());
                row.insert(ROW_PAGE.into(), n.id.to_string());
                let stamp = |t: DateTime<Utc>| t.with_timezone(&Local).format("%Y-%m-%d %H:%M");
                row.insert(ROW_CREATED.into(), stamp(n.created_at).to_string());
                row.insert(ROW_EDITED.into(), stamp(n.updated_at).to_string());
                placed.push((old.get(&n.id).map_or(usize::MAX, |o| o.0), row));
            }
            // Rows keep their places; pages that are new here come last.
            placed.sort_by_key(|p| p.0);
            rows.extend(placed.into_iter().map(|p| p.1));
            let base = &mut self.bases[bi];
            base.seen = rows
                .iter()
                .filter_map(|r| Some((Uuid::parse_str(r.get(ROW_ID)?).ok()?, r.clone())))
                .collect();
            base.rows = rows;
            base.adopt_properties();
            base.forget_marks();
        } else {
            let pages: FxHashMap<Uuid, Row> = {
                let base = &self.bases[bi];
                let ids = base.rows.iter().filter_map(|r| r.get(ROW_PAGE));
                ids.filter_map(|p| Uuid::parse_str(p).ok())
                    .filter_map(|id| Some((id, &self.notes[*at.get(&id)?])))
                    .filter(|(_, n)| !n.trashed)
                    .map(|(id, n)| (id, row_of(n, base, &titles)))
                    .collect()
            };
            let base = &mut self.bases[bi];
            let columns = base.columns.clone();
            for row in &mut base.rows {
                let id = row.get(ROW_PAGE).and_then(|p| Uuid::parse_str(p).ok());
                let Some((id, page)) = id.and_then(|id| Some((id, pages.get(&id)?))) else {
                    continue;
                };
                for col in &columns {
                    let new = page.get(col).map_or("", String::as_str);
                    if row.get(col).map_or("", String::as_str) != new {
                        row.insert(col.clone(), new.to_owned());
                        self.dirty = true;
                    }
                }
                base.seen.insert(id, row.clone());
            }
        }
    }

    /// Whether the page at `i` belongs in a database of `source`.
    fn shows(&mut self, source: Option<&PageSource>, i: usize) -> bool {
        let n = &self.notes[i];
        if n.trashed {
            return false;
        }
        match source {
            None => false,
            Some(PageSource::Under(p)) => n.parent_id == Some(*p),
            Some(PageSource::Tag(want)) => {
                let slot = self.rows_state.tags.entry(n.id).or_default();
                if slot.0 != n.updated_at || slot.1 != n.tags.len() {
                    let own = note_tags(n).iter().map(|t| t.to_lowercase()).collect();
                    *slot = (n.updated_at, n.tags.len(), own);
                }
                has_tag(&slot.2, &want.to_lowercase())
            }
        }
    }

    /// Points links at the new titles, once nobody is typing them any more.
    pub fn finish_row_renames(&mut self) -> usize {
        let mut count = 0;
        for (id, old) in std::mem::take(&mut self.rows_state.renamed) {
            if let Some(new) = self
                .notes
                .iter()
                .find(|n| n.id == id)
                .map(|n| n.title.clone())
            {
                count += super::knowledge_vault::rename_links(self, id, &old, &new);
            }
        }
        count
    }

    /// The database for a source, made on first use.
    pub fn database_of(&mut self, source: PageSource) -> Uuid {
        if let Some(b) = self
            .bases
            .iter()
            .find(|b| b.pages.as_ref() == Some(&source))
        {
            return b.id;
        }
        let name = match &source {
            PageSource::Tag(t) => tag_title(t),
            PageSource::Under(p) => {
                let page = self.notes.iter().find(|n| n.id == *p);
                page.map_or_else(|| "Pages".into(), |n| n.title.clone())
            }
        };
        let base = KnowledgeBase::of_pages(&name, source);
        let id = base.id;
        self.bases.push(base);
        self.sync_rows();
        self.dirty = true;
        id
    }
}

#[cfg(test)]
mod tests {
    use super::super::knowledge_db::DbRelation;
    use super::*;

    fn space(pages: &[(&str, &[&str])]) -> KnowledgeSpace {
        let mut ks = KnowledgeSpace::default();
        ks.notes.clear();
        ks.bases.clear();
        for (title, tags) in pages {
            let mut n = blank(title);
            n.tags = tags.iter().map(|t| (*t).to_owned()).collect();
            ks.notes.push(n.into());
        }
        ks
    }

    fn names(ks: &KnowledgeSpace, b: usize) -> Vec<&str> {
        ks.bases[b]
            .rows
            .iter()
            .map(|r| r["Name"].as_str())
            .collect()
    }

    fn page<'a>(ks: &'a mut KnowledgeSpace, title: &str) -> &'a mut KnowledgeNote {
        ks.notes.iter_mut().find(|n| n.title == title).unwrap()
    }

    #[test]
    fn a_tag_makes_a_page_a_row_and_edits_go_both_ways() {
        let mut ks = space(&[
            ("Dune", &["book"]),
            ("Emma", &["Book/classic"]),
            ("Bookshop", &["bookshop"]),
        ]);
        page(&mut ks, "Dune")
            .properties
            .insert("Pages".into(), "612".into());
        ks.database_of(PageSource::Tag("book".into()));
        assert_eq!(names(&ks, 0), ["Dune", "Emma"]);
        assert!(ks.bases[0].columns.contains(&"Pages".to_owned()));
        assert_eq!(ks.bases[0].prop_types["Pages"], DbPropKind::Number);

        // A board moves the card: the page gets the status.
        ks.bases[0].rows[1].insert("Status".into(), "Done".into());
        ks.sync_rows();
        assert_eq!(page(&mut ks, "Emma").properties["Status"], "Done");
        // The page changes: the row follows.
        let n = page(&mut ks, "Emma");
        n.properties.insert("Status".into(), "Planned".into());
        n.updated_at = Utc::now();
        ks.sync_rows();
        assert_eq!(ks.bases[0].rows[1]["Status"], "Planned");
        // An emptied cell leaves no empty property behind.
        ks.bases[0].rows[1].insert("Status".into(), String::new());
        ks.sync_rows();
        assert!(!page(&mut ks, "Emma").properties.contains_key("Status"));
        // Nothing left to do.
        ks.dirty = false;
        ks.sync_rows();
        assert!(!ks.dirty);
    }

    #[test]
    fn rows_can_be_added_renamed_and_deleted() {
        let mut ks = space(&[("Dune", &["book"]), ("Log", &[])]);
        let link = "Read [[Dune]]";
        ks.notes[1].blocks = super::super::knowledge_vault::blocks_from_markdown(link);
        ks.database_of(PageSource::Tag("book".into()));
        ks.bases[0].rows.push(Row::from([
            ("Name".into(), "Emma".into()),
            (TAGS.into(), "read".into()),
        ]));
        ks.sync_rows();
        assert_eq!(names(&ks, 0), ["Dune", "Emma"]);
        assert_eq!(page(&mut ks, "Emma").tags, ["book", "read"]);

        ks.bases[0].rows[0].insert("Name".into(), "Dune Messiah".into());
        ks.sync_rows();
        assert_eq!(ks.finish_row_renames(), 1);
        assert_eq!(page(&mut ks, "Log").blocks[0].text, "Read [[Dune Messiah]]");

        ks.bases[0].rows.remove(0);
        ks.sync_rows();
        assert_eq!(ks.trashed_now.take().unwrap().1, "Dune Messiah");
        assert!(page(&mut ks, "Dune Messiah").trashed);
        // Taken out of the trash, it is back in the database.
        page(&mut ks, "Dune Messiah").trashed = false;
        ks.sync_rows();
        assert_eq!(names(&ks, 0), ["Emma", "Dune Messiah"]);
        // Without the tag it only leaves the database.
        ks.bases[0].rows[0].insert(TAGS.into(), "read".into());
        ks.sync_rows();
        assert_eq!(names(&ks, 0), ["Dune Messiah"]);
        assert!(!page(&mut ks, "Emma").trashed);
    }

    #[test]
    fn one_page_in_two_databases_stays_one_page() {
        let mut ks = space(&[("Essay", &["school", "draft"])]);
        ks.database_of(PageSource::Tag("school".into()));
        ks.database_of(PageSource::Tag("draft".into()));
        ks.bases[0].rows[0].insert("Due".into(), "2026-12-30".into());
        ks.sync_rows();
        assert_eq!(ks.bases[1].rows[0]["Due"], "2026-12-30");
        ks.bases[1].rows[0].insert("Due".into(), "2027-01-02".into());
        ks.sync_rows();
        ks.sync_rows();
        assert_eq!(ks.bases[0].rows[0]["Due"], "2027-01-02");
        assert_eq!(ks.notes.len(), 1);
    }

    #[test]
    fn obsidian_can_open_a_database_of_pages() {
        let mut ks = space(&[("Dune", &["book"])]);
        page(&mut ks, "Dune")
            .properties
            .insert("Read on".into(), "2026-01-02".into());
        ks.database_of(PageSource::Tag("book".into()));
        let file = ks.bases[0].obsidian_base(&FxHashMap::default());
        assert!(file.contains("- file.hasTag(\"book\")"), "{file}");
        assert!(file.contains("note[\"Read on\"]"), "{file}");
        assert!(
            file.contains("type: cards") && file.contains("property: note.Status"),
            "{file}"
        );
    }

    #[test]
    fn relations_are_kept_as_links_on_the_page() {
        let mut ks = space(&[("Dune", &["book"]), ("Herbert", &["author"])]);
        let books = ks.database_of(PageSource::Tag("book".into()));
        let authors = ks.database_of(PageSource::Tag("author".into()));
        let herbert = ks.notes[1].id;
        let base = ks.bases.iter_mut().find(|b| b.id == books).unwrap();
        base.columns.push("Author".into());
        base.prop_types
            .insert("Author".into(), DbPropKind::Relation);
        let rel = DbRelation {
            target: authors,
            ..Default::default()
        };
        base.relations.insert("Author".into(), rel);
        base.rows[0].insert("Author".into(), herbert.to_string());
        ks.sync_rows();
        assert_eq!(ks.notes[0].properties["Author"], "[[Herbert]]");
        assert_eq!(ks.bases[0].rows[0]["Author"], herbert.to_string());
    }

    #[test]
    fn sub_pages_make_a_database_and_survive_a_restart() {
        let mut ks = space(&[("Trips", &[]), ("Lisbon", &[]), ("Oslo", &[])]);
        let trips = ks.notes[0].id;
        ks.notes[1].parent_id = Some(trips);
        ks.notes[2].parent_id = Some(trips);
        ks.database_of(PageSource::Under(trips));
        assert_eq!(ks.bases[0].name, "Trips");
        let json = serde_json::to_string(&ks.bases[0]).unwrap();
        ks.bases[0] = serde_json::from_str(&json).unwrap();
        // The page changed while the app was closed.
        ks.notes[2]
            .properties
            .insert("Due".into(), "2027-05-01".into());
        ks.sync_rows();
        assert_eq!(names(&ks, 0), ["Lisbon", "Oslo"]);
        assert_eq!(ks.bases[0].rows[1]["Due"], "2027-05-01");
        assert!(ks.notes.iter().all(|n| !n.trashed));
    }

    #[test]
    fn the_page_of_an_ordinary_row_follows_it() {
        let mut ks = space(&[]);
        let mut base = KnowledgeBase::empty("Tasks");
        base.rows.push(Row::from([("Name".into(), "Essay".into())]));
        base.prepare();
        let id = base.id;
        ks.bases.push(base);
        let p = ks.open_or_create_row_page(id, 0).unwrap();
        ks.sync_rows();
        ks.bases[0].rows[0].insert("Status".into(), "Done".into());
        ks.sync_rows();
        assert_eq!(ks.notes[0].properties["Status"], "Done");
        ks.notes[0].title = "Essay on Emma".into();
        ks.sync_rows();
        assert_eq!(names(&ks, 0), ["Essay on Emma"]);
        // Deleting the row does not take the page along.
        ks.bases[0].rows.clear();
        ks.sync_rows();
        assert!(!ks.notes.iter().find(|n| n.id == p).unwrap().trashed);
    }
}
