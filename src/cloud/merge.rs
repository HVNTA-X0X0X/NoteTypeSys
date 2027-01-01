//! Three-way merge of a notebook edited on two computers.
//!
//! `base` is the copy both sides last agreed on, `local` is this computer's copy, `remote` is the
//! cloud's. The merge works page by page (pages have stable ids):
//!
//! * a page only one side changed takes that side's version;
//! * a page both sides changed is merged item by item (see below);
//! * a page one side deleted is deleted, unless the other side edited it, then it stays;
//! * pages added on either side are kept, placed where they were relative to their neighbours;
//! * notebook-level settings (title, cover, tags, ...) merge field by field, ours winning a clash;
//!   layers, recordings and databases merge item by item, the text of a text document paragraph
//!   by paragraph.
//!
//! Inside a page every list whose items have an id (strokes, text boxes, images, ...) follows the
//! same rules as the pages: a change or deletion made on one side is taken, an edit beats a
//! deletion, and an item both sides changed merges field by field. When both wrote something
//! different into the same item, ours stays and the cloud's version is put right beside it.
//!
//! Whatever cannot be merged like that (the page was resized or turned on one side, or a field
//! this file does not know clashes) keeps our page and adds the cloud's version as an extra page
//! right after it, so nothing anyone wrote is lost.
//!
//! Strokes are compared as they are, because a page can hold thousands of them. Everything else
//! goes through JSON, so a new field merges by itself.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use serde_json::{Map, Value};
use uuid::Uuid;

use super::merge_text::{both_changed, merge_text};
use crate::model::archive::NotebookAssets;
use crate::model::document::{Notebook, Page};
use crate::model::ink::Stroke;

#[derive(Debug, Clone, PartialEq)]
pub enum ConflictKind {
    /// Both sides edited the page; the cloud version was kept as a copy. `copy_id` is the extra
    /// page, or the first item doubled inside the page when the rest of the page could be merged.
    BothEdited { copy_id: Uuid },
    /// One side deleted the page, the other edited it; the page was kept.
    EditedVsDeleted,
    /// Both sides rewrote a paragraph of a text document; both versions were kept.
    Text,
    /// Both sides changed a notebook or page setting; ours was kept.
    Setting(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub page_id: Option<Uuid>,
    pub kind: ConflictKind,
}

pub struct Merged {
    pub notebook: Notebook,
    pub assets: NotebookAssets,
    pub conflicts: Vec<Conflict>,
}

/// Lists where an item changed on both sides can stand twice, ours and the cloud's.
const BESIDE: [&str; 15] = [
    "strokes",
    "shapes",
    "text_boxes",
    "images",
    "tape_strips",
    "sticky_notes",
    "text_markups",
    "canvas_notations",
    "measurements",
    "blocks",
    "watermarks",
    "redactions",
    "comments",
    "replies",
    "rows",
];

/// Item fields that say where something is or how it looks. When both sides changed one, ours is
/// kept without a second item: nothing written is lost.
const LOOKS: [&str; 18] = [
    "x",
    "y",
    "width",
    "height",
    "rotation_deg",
    "z",
    "z_layer",
    "aabb",
    "color",
    "stroke_color",
    "fill_color",
    "background",
    "opacity",
    "font",
    "font_size_pt",
    "base_width_mm",
    "stroke_width_mm",
    "layer_id",
];

/// Page fields the app works out by itself: ours is kept without a word.
const WORKED_OUT: [&str; 7] = [
    "paper_look",
    "connector_links",
    "math_results",
    "recognized_ink",
    "ocr_spans",
    "pdf_text_spans",
    "pdf_links",
];

/// Page fields where ours is kept and the clash is reported, like a notebook setting.
const PAGE_SETTINGS: [&str; 6] = [
    "template",
    "theme",
    "margin_fill",
    "scale",
    "crop_margins_mm",
    "parent_page_id",
];

/// Maps whose entries are independent of each other. Any other object is one value.
const MAPS: [&str; 5] = [
    "cells",
    "custom_fields",
    "pdf_form_values",
    "alts",
    "passthrough_parts",
];

/// Fields that describe each other, so they must come from the same side.
const TOGETHER: [[&str; 2]; 1] = [["text", "spans"]];

fn same_stroke(a: &Stroke, b: &Stroke) -> bool {
    // A stroke with a NaN in it is not even equal to itself; only then compare what is written.
    a == b
        || (*a != a.clone()
            && serde_json::to_vec(a).unwrap_or_default()
                == serde_json::to_vec(b).unwrap_or_default())
}

fn same_strokes(a: &[Stroke], b: &[Stroke]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_stroke(a, b))
}

/// The page as JSON, without its strokes.
fn page_fields(p: &Page) -> Map<String, Value> {
    let mut p = p.clone();
    p.strokes.clear();
    match serde_json::to_value(p) {
        Ok(Value::Object(m)) => m,
        _ => Default::default(),
    }
}

fn same_page(a: &Page, b: &Page) -> bool {
    same_strokes(&a.strokes, &b.strokes) && page_fields(a) == page_fields(b)
}

/// Everything but the pages and bookkeeping, as JSON, for field-wise comparison.
fn settings_of(nb: &Notebook) -> Map<String, Value> {
    let mut nb = nb.clone();
    nb.pages.clear();
    nb.deleted_pages.clear();
    match serde_json::to_value(nb) {
        Ok(Value::Object(mut m)) => {
            for k in ["pages", "deleted_pages", "modified_at", "revision"] {
                m.remove(k);
            }
            m
        }
        _ => Default::default(),
    }
}

fn restricted<K: Copy + Eq + Hash>(order: &[K], keep: &HashSet<K>) -> Vec<K> {
    order.iter().copied().filter(|i| keep.contains(i)).collect()
}

/// The order of the kept ids: whichever side reordered wins (ours if both did); the other side's
/// new ones slot in after the neighbour they had there.
fn merged_order<K: Copy + Eq + Hash>(
    base: Option<&[K]>,
    local: &[K],
    remote: &[K],
    kept: &HashSet<K>,
) -> Vec<K> {
    let reordered = |ids: &[K]| {
        let base = base.unwrap_or_default();
        let in_base: HashSet<K> = base.iter().copied().collect();
        let in_ids: HashSet<K> = ids.iter().copied().collect();
        restricted(ids, &in_base) != restricted(base, &in_ids)
    };
    let (primary, secondary) = if base.is_some() && !reordered(local) && reordered(remote) {
        (remote, local)
    } else {
        (local, remote)
    };
    let primary = restricted(primary, kept);
    let known: HashSet<K> = primary.iter().copied().collect();
    let mut after: HashMap<Option<K>, Vec<K>> = HashMap::new();
    let mut prev = None;
    for id in restricted(secondary, kept) {
        if known.contains(&id) {
            prev = Some(id);
        } else {
            after.entry(prev).or_default().push(id);
        }
    }
    let mut order = after.remove(&None).unwrap_or_default();
    for id in primary {
        order.push(id);
        order.extend(after.remove(&Some(id)).unwrap_or_default());
    }
    order
}

/// Merge three versions of a list by the ids of its items. `both` gets an item both sides changed
/// (base, ours, cloud's) and gives the merged one, and a second one to put right after it.
/// `None` when an item has no id or an id comes twice.
fn merge_list<T: Clone>(
    base: &[T],
    local: &[T],
    remote: &[T],
    id: impl Fn(&T) -> Option<Uuid>,
    same: impl Fn(&T, &T) -> bool,
    mut both: impl FnMut(Option<&T>, &T, &T) -> (T, Option<T>),
) -> Option<Vec<T>> {
    let index = |list| by_id(list, &id);
    let ((bi, b), (li, l), (ri, r)) = (index(base)?, index(local)?, index(remote)?);
    let mut kept: HashMap<Uuid, (T, Option<T>)> = HashMap::new();
    for i in li.iter().chain(ri.iter().filter(|i| !l.contains_key(*i))) {
        let old = b.get(i).copied();
        let item = match (l.get(i).copied(), r.get(i).copied()) {
            (Some(l), Some(r)) if same(l, r) || old.is_some_and(|b| same(b, r)) => {
                (l.clone(), None)
            }
            (Some(l), Some(r)) if old.is_some_and(|b| same(b, l)) => (r.clone(), None),
            (Some(l), Some(r)) => both(old, l, r),
            // On one side only: new there, or deleted on the other, which an edit survives.
            (Some(x), None) | (None, Some(x)) if !old.is_some_and(|b| same(b, x)) => {
                (x.clone(), None)
            }
            _ => continue,
        };
        kept.insert(*i, item);
    }
    let ids = kept.keys().copied().collect();
    let mut out = Vec::with_capacity(kept.len());
    for i in merged_order(Some(&bi), &li, &ri, &ids) {
        if let Some((item, copy)) = kept.remove(&i) {
            out.push(item);
            out.extend(copy);
        }
    }
    Some(out)
}

/// The ids of a list in order, and its items by id; `None` when an id is missing or comes twice.
#[allow(clippy::type_complexity)]
fn by_id<'a, T>(
    list: &'a [T],
    id: &impl Fn(&T) -> Option<Uuid>,
) -> Option<(Vec<Uuid>, HashMap<Uuid, &'a T>)> {
    let ids: Vec<Uuid> = list.iter().map(id).collect::<Option<_>>()?;
    let map: HashMap<Uuid, &T> = ids.iter().copied().zip(list).collect();
    (map.len() == ids.len()).then_some((ids, map))
}

/// A connector's link has no id of its own, but there is only one per shape.
fn value_id(v: &Value) -> Option<Uuid> {
    let id = v.get("id").or_else(|| v.get("shape_id"))?;
    Uuid::parse_str(id.as_str()?).ok()
}

/// Give an item, and everything inside it, ids of its own.
fn renew_ids(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                if k == "id" {
                    *v = Uuid::new_v4().to_string().into();
                } else {
                    renew_ids(v);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(renew_ids),
        _ => {}
    }
}

/// Move `copy` off `ours` when the two cover each other: below it, or a little aside at the foot
/// of the page. Only for things with a place and a size; ink stays where it was drawn.
fn move_aside(ours: &Value, copy: &mut Value, page_height: f64) {
    let rect = |v: &Value| {
        let n = |k| v.get(k).and_then(Value::as_f64);
        Some((n("x")?, n("y")?, n("width")?, n("height")?))
    };
    let (Some((x, y, w, h)), Some((cx, cy, cw, ch))) = (rect(ours), rect(copy)) else {
        return;
    };
    if cx >= x + w || x >= cx + cw || cy >= y + h || y >= cy + ch {
        return;
    }
    let below = y + h + 2.0;
    if below + ch <= page_height {
        copy["y"] = below.into();
    } else {
        copy["x"] = (cx + 5.0).into();
        copy["y"] = (cy + 5.0).into();
    }
}

/// Merges JSON fields and items, and remembers what it had to put in twice.
#[derive(Default)]
pub(super) struct Merger {
    copied: Vec<Uuid>,
    /// Shapes that are glued connectors: their points follow the shapes they join.
    connectors: HashSet<Uuid>,
    page_height: f64,
}

impl Merger {
    /// Merge objects field by field. Also gives the fields where the cloud's change is missing
    /// from the result because ours clashed with it.
    pub(super) fn fields(
        &mut self,
        base: &Map<String, Value>,
        local: &Map<String, Value>,
        remote: &Map<String, Value>,
    ) -> (Map<String, Value>, Vec<String>) {
        let (mut out, mut clashes) = (Map::new(), Vec::new());
        let changed = |side: &Map<String, Value>, k: &str| side.get(k) != base.get(k);
        let stuck: Vec<&str> = TOGETHER
            .iter()
            .filter(|g| {
                g.iter().any(|k| changed(local, k))
                    && g.iter().any(|k| changed(remote, k))
                    && g.iter().any(|k| local.get(*k) != remote.get(*k))
            })
            .flatten()
            .copied()
            .collect();
        for k in local
            .keys()
            .chain(remote.keys().filter(|k| !local.contains_key(*k)))
        {
            let (b, l, r) = (base.get(k), local.get(k), remote.get(k));
            let value = if stuck.contains(&k.as_str()) {
                if l != r {
                    clashes.push(k.clone());
                }
                l.cloned()
            } else if l == r || r == b {
                l.cloned()
            } else if l == b {
                r.cloned()
            } else {
                let (value, clash) = self.clash(k, b, l, r);
                if clash {
                    clashes.push(k.clone());
                }
                value
            };
            if let Some(v) = value {
                out.insert(k.clone(), v);
            }
        }
        (out, clashes)
    }

    /// A field both sides changed. Lists and maps may still merge entry by entry, otherwise ours
    /// is kept; `true` when something of the cloud's is missing from the result.
    fn clash(
        &mut self,
        name: &str,
        base: Option<&Value>,
        local: Option<&Value>,
        remote: Option<&Value>,
    ) -> (Option<Value>, bool) {
        // Empty lists and maps are often left out of the file.
        let none = Map::new();
        let map = |v: Option<&Value>| v.map_or(Some(none.clone()), |v| v.as_object().cloned());
        let list = |v: Option<&Value>| v.map_or(Some(Vec::new()), |v| v.as_array().cloned());
        if MAPS.contains(&name)
            && let (Some(b), Some(l), Some(r)) = (map(base), map(local), map(remote))
        {
            let (m, clashes) = self.fields(&b, &l, &r);
            return (Some(Value::Object(m)), !clashes.is_empty());
        }
        let mut clash = false;
        if let (Some(b), Some(l), Some(r)) = (list(base), list(local), list(remote))
            && let Some(merged) = merge_list(&b, &l, &r, value_id, PartialEq::eq, |b, l, r| {
                let (item, copy, lost) = self.item(name, b, l, r);
                clash |= lost;
                (item, copy)
            })
        {
            return (Some(Value::Array(merged)), clash);
        }
        (local.cloned(), true)
    }

    /// An item of the list `name` both sides changed: the merged item, the cloud's version to put
    /// beside it when both wrote something different, and whether that was needed but not possible.
    fn item(
        &mut self,
        name: &str,
        base: Option<&Value>,
        local: &Value,
        remote: &Value,
    ) -> (Value, Option<Value>, bool) {
        let none = Map::new();
        let (Some(l), Some(r)) = (local.as_object(), remote.as_object()) else {
            return (local.clone(), None, true);
        };
        let b = base.and_then(Value::as_object).unwrap_or(&none);
        let before = self.copied.len();
        let (merged, clashes) = self.fields(b, l, r);
        let merged = Value::Object(merged);
        let glued = value_id(local).is_some_and(|i| self.connectors.contains(&i));
        if clashes
            .iter()
            .all(|k| LOOKS.contains(&k.as_str()) || (glued && k == "points"))
        {
            return (merged, None, false);
        }
        if !BESIDE.contains(&name) {
            return (merged, None, true);
        }
        // The whole item is doubled, so nothing inside it needs to be.
        self.copied.truncate(before);
        let mut copy = remote.clone();
        renew_ids(&mut copy);
        if let Some(m) = copy.as_object_mut() {
            // A synced block would be overwritten with our text again.
            m.remove("sync_group_id");
        }
        move_aside(&merged, &mut copy, self.page_height);
        self.copied.extend(value_id(&copy));
        (merged, Some(copy), false)
    }

    fn stroke(
        &mut self,
        base: Option<&Stroke>,
        local: &Stroke,
        remote: &Stroke,
    ) -> (Stroke, Option<Stroke>) {
        let json = |s: &Stroke| serde_json::to_value(s).unwrap_or(Value::Null);
        let back = |v: Value| -> Option<Stroke> {
            let mut s: Stroke = serde_json::from_value(v).ok()?;
            s.recompute_aabb();
            Some(s)
        };
        let before = self.copied.len();
        let (merged, copy, _) = self.item(
            "strokes",
            base.map(json).as_ref(),
            &json(local),
            &json(remote),
        );
        match (back(merged), copy.map(back)) {
            (Some(m), None) => (m, None),
            (Some(m), Some(Some(c))) => (m, Some(c)),
            // Not readable again (a broken number): keep both as they are.
            _ => {
                let mut copy = remote.clone();
                copy.id = Uuid::new_v4();
                self.copied.truncate(before);
                self.copied.push(copy.id);
                (local.clone(), Some(copy))
            }
        }
    }
}

struct MergedPage {
    page: Page,
    /// Items of the cloud's put beside ours.
    copied: Vec<Uuid>,
    /// Page settings where ours was kept.
    settings: Vec<String>,
}

/// Merge a page both sides changed. `None` when that is not possible without losing something.
fn merge_page(base: &Page, local: &Page, remote: &Page) -> Option<MergedPage> {
    // Resizing or turning a page moves everything on it, so the places no longer match.
    let paper = |p: &Page| (p.width_mm, p.height_mm, p.rotation_deg);
    if paper(local) != paper(remote) {
        return None;
    }
    let mut merger = Merger {
        connectors: local
            .connector_links
            .iter()
            .chain(&remote.connector_links)
            .map(|c| c.shape_id)
            .collect(),
        page_height: local.effective_dimensions_mm().1.into(),
        ..Default::default()
    };
    let (fields, clashes) = merger.fields(
        &page_fields(base),
        &page_fields(local),
        &page_fields(remote),
    );
    let mut settings = Vec::new();
    for k in clashes {
        if PAGE_SETTINGS.contains(&k.as_str()) {
            settings.push(k);
        } else if !WORKED_OUT.contains(&k.as_str()) {
            return None;
        }
    }
    let mut page: Page = serde_json::from_value(Value::Object(fields)).ok()?;
    page.strokes = if same_strokes(&base.strokes, &local.strokes) {
        remote.strokes.clone()
    } else if same_strokes(&base.strokes, &remote.strokes) {
        local.strokes.clone()
    } else {
        merge_list(
            &base.strokes,
            &local.strokes,
            &remote.strokes,
            |s| Some(s.id),
            same_stroke,
            |b, l, r| merger.stroke(b, l, r),
        )?
    };
    // Both sides may have read the same handwriting: one reading per stroke is enough.
    let ours: HashSet<Uuid> = local.recognized_ink.iter().map(|s| s.id).collect();
    let read: HashSet<Uuid> = page
        .recognized_ink
        .iter()
        .filter(|s| ours.contains(&s.id))
        .flat_map(|s| s.stroke_ids.iter().copied())
        .collect();
    page.recognized_ink
        .retain(|s| ours.contains(&s.id) || !s.stroke_ids.iter().any(|i| read.contains(i)));
    Some(MergedPage {
        page,
        copied: merger.copied,
        settings,
    })
}

pub fn merge3(
    base: Option<&Notebook>,
    local: &Notebook,
    remote: &Notebook,
    local_assets: &NotebookAssets,
    remote_assets: &NotebookAssets,
) -> Merged {
    let mut conflicts = Vec::new();

    // ---- settings
    let text = both_changed(base, local, remote).then(|| merge_text(base, local, remote));
    let mut theirs = settings_of(remote);
    let ours = settings_of(text.as_ref().map_or(local, |t| &t.local));
    if text.is_some() {
        for k in ["flow_text", "flow_attrs", "word_data"] {
            // Merged already: the same on both sides. The document data is left out when empty.
            match ours.get(k) {
                Some(v) => theirs.insert(k.into(), v.clone()),
                None => theirs.remove(k),
            };
        }
    }
    let mut merger = Merger::default();
    let (mut settings, mut clashes) =
        merger.fields(&base.map(settings_of).unwrap_or_default(), &ours, &theirs);
    if let Some(t) = text {
        clashes.extend(t.settings);
        conflicts.extend(t.twice.then_some(Conflict {
            page_id: None,
            kind: ConflictKind::Text,
        }));
    }
    if !merger.copied.is_empty() && !clashes.iter().any(|k| k == "databases") {
        // Only databases have items (rows) that can stand twice.
        clashes.push("databases".into());
    }
    conflicts.extend(clashes.into_iter().map(|k| Conflict {
        page_id: None,
        kind: ConflictKind::Setting(k),
    }));
    settings.insert("pages".into(), Value::Array(Vec::new()));
    let mut notebook = match serde_json::from_value::<Notebook>(Value::Object(settings)) {
        Ok(n) => Notebook {
            deleted_pages: local.deleted_pages.clone(),
            ..n
        },
        Err(_) => local.clone(),
    };

    // ---- pages
    fn pages_by_id(nb: &Notebook) -> HashMap<Uuid, &Page> {
        nb.pages.iter().map(|p| (p.id, p)).collect()
    }
    let (lp, rp) = (pages_by_id(local), pages_by_id(remote));
    let bp: HashMap<Uuid, &Page> = base.map(pages_by_id).unwrap_or_default();
    let all: Vec<Uuid> = {
        let mut seen = HashSet::new();
        local
            .pages
            .iter()
            .chain(remote.pages.iter())
            .map(|p| p.id)
            .filter(|i| seen.insert(*i))
            .collect()
    };
    let mut kept: HashMap<Uuid, Page> = HashMap::new();
    let mut copies: HashMap<Uuid, Page> = HashMap::new();
    for id in all {
        let (l, r, b) = (
            lp.get(&id).copied(),
            rp.get(&id).copied(),
            bp.get(&id).copied(),
        );
        match (l, r) {
            (Some(l), Some(r)) => {
                if same_page(l, r) || b.is_some_and(|b| same_page(b, r)) {
                    kept.insert(id, l.clone());
                } else if b.is_some_and(|b| same_page(b, l)) {
                    kept.insert(id, r.clone());
                } else if let Some(m) = b.and_then(|b| merge_page(b, l, r)) {
                    conflicts.extend(m.settings.into_iter().map(|k| Conflict {
                        page_id: Some(id),
                        kind: ConflictKind::Setting(k),
                    }));
                    if let Some(&copy_id) = m.copied.first() {
                        conflicts.push(Conflict {
                            page_id: Some(id),
                            kind: ConflictKind::BothEdited { copy_id },
                        });
                    }
                    kept.insert(id, m.page);
                } else {
                    let mut copy = r.clone();
                    copy.id = Uuid::new_v4();
                    conflicts.push(Conflict {
                        page_id: Some(id),
                        kind: ConflictKind::BothEdited { copy_id: copy.id },
                    });
                    kept.insert(id, l.clone());
                    copies.insert(id, copy);
                }
            }
            (Some(p), None) | (None, Some(p)) => {
                // Present on one side only: new there, or deleted on the other.
                match b {
                    Some(b) if same_page(b, p) => {} // deleted by the other side, untouched here
                    Some(_) => {
                        conflicts.push(Conflict {
                            page_id: Some(id),
                            kind: ConflictKind::EditedVsDeleted,
                        });
                        kept.insert(id, p.clone());
                    }
                    None => {
                        kept.insert(id, p.clone());
                    }
                }
            }
            (None, None) => {}
        }
    }

    // ---- order
    let ids = |nb: &Notebook| -> Vec<Uuid> { nb.pages.iter().map(|p| p.id).collect() };
    let order = merged_order(
        base.map(ids).as_deref(),
        &ids(local),
        &ids(remote),
        &kept.keys().copied().collect(),
    );
    let mut pages = Vec::new();
    for id in order {
        if let Some(p) = kept.remove(&id) {
            pages.push(p);
        }
        if let Some(c) = copies.remove(&id) {
            pages.push(c);
        }
    }
    if pages.is_empty() {
        pages = local.pages.clone();
    }
    notebook.pages = pages;

    // ---- the rest
    let mut seen: HashSet<Uuid> = notebook.deleted_pages.iter().map(|d| d.page.id).collect();
    for d in &remote.deleted_pages {
        if seen.insert(d.page.id) && !notebook.pages.iter().any(|p| p.id == d.page.id) {
            notebook.deleted_pages.push(d.clone());
        }
    }
    notebook.modified_at = local.modified_at.max(remote.modified_at);
    notebook.revision = local.revision.max(remote.revision) + 1;

    let mut assets = local_assets.clone();
    for (name, bytes) in &remote_assets.files {
        if !assets.files.contains_key(name) {
            assets.files.insert(name.clone(), bytes.clone());
        }
    }
    Merged {
        notebook,
        assets,
        conflicts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};

    fn nb(pages: usize) -> Notebook {
        let mut n = Notebook::new(
            "Maths",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        while n.pages.len() < pages {
            n.pages.push(Page::new(
                PaperSize::A4,
                PaperTemplate::Blank,
                PaperTheme::White,
            ));
        }
        n
    }

    /// "Edit" a page: any visible change to its content.
    fn edit(n: &mut Notebook, i: usize, w: f32) {
        n.pages[i].width_mm = w;
    }

    fn ids(n: &Notebook) -> Vec<Uuid> {
        n.pages.iter().map(|p| p.id).collect()
    }

    fn run(base: &Notebook, local: &Notebook, remote: &Notebook) -> Merged {
        merge3(
            Some(base),
            local,
            remote,
            &NotebookAssets::default(),
            &NotebookAssets::default(),
        )
    }

    #[test]
    fn edits_on_different_pages_both_survive() {
        let base = nb(3);
        let (mut local, mut remote) = (base.clone(), base.clone());
        edit(&mut local, 0, 111.0);
        edit(&mut remote, 2, 222.0);
        let m = run(&base, &local, &remote);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        assert_eq!(m.notebook.pages.len(), 3);
        assert_eq!(m.notebook.pages[0].width_mm, 111.0);
        assert_eq!(m.notebook.pages[2].width_mm, 222.0);
    }

    #[test]
    fn the_same_page_edited_on_both_sides_keeps_both_versions() {
        let base = nb(2);
        let (mut local, mut remote) = (base.clone(), base.clone());
        edit(&mut local, 1, 100.0);
        edit(&mut remote, 1, 200.0);
        let m = run(&base, &local, &remote);
        assert_eq!(m.notebook.pages.len(), 3, "our page plus the cloud's copy");
        assert_eq!(m.notebook.pages[1].width_mm, 100.0);
        assert_eq!(m.notebook.pages[2].width_mm, 200.0);
        let Some(Conflict {
            kind: ConflictKind::BothEdited { copy_id },
            page_id: Some(pid),
        }) = m.conflicts.first().cloned()
        else {
            panic!("{:?}", m.conflicts)
        };
        assert_eq!(pid, base.pages[1].id);
        assert_eq!(m.notebook.pages[2].id, copy_id);
        assert_ne!(copy_id, pid);
    }

    #[test]
    fn deletions_apply_unless_the_other_side_edited_the_page() {
        let base = nb(3);
        // remote deletes page 0 untouched here; local deletes page 2 which remote edited
        let mut local = base.clone();
        let mut remote = base.clone();
        remote.pages.remove(0);
        local.pages.remove(2);
        edit(&mut remote, 1, 333.0); // remote's page index 1 is the base's page 2
        let m = run(&base, &local, &remote);
        assert_eq!(
            ids(&m.notebook),
            vec![base.pages[1].id, base.pages[2].id],
            "page 0 gone, edited page 2 kept"
        );
        assert_eq!(m.notebook.pages[1].width_mm, 333.0);
        assert!(m.conflicts.iter().any(
            |c| c.kind == ConflictKind::EditedVsDeleted && c.page_id == Some(base.pages[2].id)
        ));
    }

    #[test]
    fn pages_added_on_both_sides_are_kept_in_place() {
        let base = nb(2);
        let (mut local, mut remote) = (base.clone(), base.clone());
        let l_new = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
        let r_new = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
        local.pages.insert(1, l_new.clone()); // after page 0
        remote.pages.push(r_new.clone()); // at the end
        let m = run(&base, &local, &remote);
        assert_eq!(
            ids(&m.notebook),
            vec![base.pages[0].id, l_new.id, base.pages[1].id, r_new.id]
        );
        assert!(m.conflicts.is_empty());
    }

    #[test]
    fn a_reorder_on_one_side_wins_over_an_untouched_order() {
        let base = nb(3);
        let local = base.clone();
        let mut remote = base.clone();
        remote.pages.reverse();
        let m = run(&base, &local, &remote);
        assert_eq!(
            ids(&m.notebook),
            vec![base.pages[2].id, base.pages[1].id, base.pages[0].id]
        );
        // And the other way round.
        let m2 = run(&base, &remote, &local);
        assert_eq!(
            ids(&m2.notebook),
            vec![base.pages[2].id, base.pages[1].id, base.pages[0].id]
        );
    }

    #[test]
    fn settings_merge_field_by_field() {
        let base = nb(1);
        let (mut local, mut remote) = (base.clone(), base.clone());
        local.title = "Renamed here".into();
        remote.favorite = true;
        let m = run(&base, &local, &remote);
        assert_eq!(m.notebook.title, "Renamed here");
        assert!(
            m.notebook.favorite,
            "the cloud's change to a different field is taken"
        );
        assert!(m.conflicts.is_empty());
        // Both renamed it: ours wins and it is reported.
        let mut remote2 = base.clone();
        remote2.title = "Renamed there".into();
        let m2 = run(&base, &local, &remote2);
        assert_eq!(m2.notebook.title, "Renamed here");
        assert!(
            m2.conflicts
                .iter()
                .any(|c| matches!(&c.kind, ConflictKind::Setting(k) if k == "title"))
        );
    }

    #[test]
    fn without_a_base_both_sides_are_kept() {
        let (a, mut b) = (nb(2), nb(2));
        b.pages = a.pages.clone();
        edit(&mut b, 0, 77.0);
        let m = merge3(
            None,
            &a,
            &b,
            &NotebookAssets::default(),
            &NotebookAssets::default(),
        );
        assert_eq!(
            m.notebook.pages.len(),
            3,
            "an unknown common ancestor must not drop the cloud's edit"
        );
    }

    #[test]
    fn assets_from_both_sides_are_combined() {
        let base = nb(1);
        let (mut la, mut ra) = (NotebookAssets::default(), NotebookAssets::default());
        la.files.insert("img_a.png".into(), vec![1]);
        ra.files.insert("img_b.png".into(), vec![2]);
        ra.files.insert("img_a.png".into(), vec![9]);
        let m = merge3(Some(&base), &base, &base, &la, &ra);
        assert_eq!(m.assets.files.len(), 2);
        assert_eq!(
            m.assets.files.get("img_a.png"),
            Some(&vec![1]),
            "ours wins a name clash"
        );
    }

    #[test]
    fn merging_identical_copies_changes_nothing() {
        let base = nb(3);
        let m = run(&base, &base, &base);
        assert_eq!(ids(&m.notebook), ids(&base));
        assert!(m.conflicts.is_empty());
        assert_eq!(m.notebook.revision, base.revision + 1);
    }

    // ---- inside one page

    use crate::model::connectors::{ConnLink, Route};
    use crate::model::ink::{
        CommentEntry, PenTool, RecognizedInkSpan, RgbaColor, StickyNote, StrokeSample, TextBox,
        VectorShape,
    };
    use crate::model::layers::DocLayer;

    fn stroke(y: f32, points: usize) -> Stroke {
        let samples = (0..points)
            .map(|i| StrokeSample {
                x: i as f32 * 0.1,
                y,
                ..Default::default()
            })
            .collect();
        Stroke::new(PenTool::FountainPen, RgbaColor::rgb(0, 0, 0), 0.5, samples)
    }

    fn text(t: &str) -> TextBox {
        TextBox {
            x: 10.0,
            y: 10.0,
            width: 50.0,
            height: 20.0,
            text: t.into(),
            ..Default::default()
        }
    }

    fn stroke_ids(p: &Page) -> Vec<Uuid> {
        p.strokes.iter().map(|s| s.id).collect()
    }

    fn same_text(a: &Page, b: &Page) -> bool {
        serde_json::to_value(a).unwrap() == serde_json::to_value(b).unwrap()
    }

    #[test]
    fn strokes_drawn_on_both_sides_share_the_page() {
        let mut base = nb(1);
        base.pages[0].strokes = vec![stroke(1.0, 5), stroke(2.0, 5)];
        let (mut local, mut remote) = (base.clone(), base.clone());
        let (a, b, c) = (stroke(3.0, 5), stroke(4.0, 5), stroke(5.0, 5));
        local.pages[0].strokes.push(a.clone());
        remote.pages[0].strokes.extend([b.clone(), c.clone()]);
        remote.pages[0].strokes.remove(0); // rubbed out there
        let m = run(&base, &local, &remote);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        assert_eq!(m.notebook.pages.len(), 1);
        assert_eq!(
            stroke_ids(&m.notebook.pages[0]),
            vec![base.pages[0].strokes[1].id, b.id, c.id, a.id]
        );
    }

    #[test]
    fn a_stroke_changed_on_both_sides_merges_or_stands_twice() {
        let mut base = nb(1);
        base.pages[0].strokes = vec![stroke(1.0, 5), stroke(2.0, 5)];
        let (mut local, mut remote) = (base.clone(), base.clone());
        // The first is coloured here and moved there, the second moved on both sides.
        local.pages[0].strokes[0].color = RgbaColor::rgb(255, 0, 0);
        remote.pages[0].strokes[0].translate(0.0, 50.0);
        local.pages[0].strokes[1].translate(0.0, 20.0);
        remote.pages[0].strokes[1].translate(0.0, 30.0);
        let m = run(&base, &local, &remote);
        let s = &m.notebook.pages[0].strokes;
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].color, RgbaColor::rgb(255, 0, 0));
        assert_eq!(s[0].samples[0].y, 51.0);
        assert_eq!(s[0].aabb, remote.pages[0].strokes[0].aabb);
        assert_eq!(s[1], local.pages[0].strokes[1]);
        assert_eq!(s[2].samples, remote.pages[0].strokes[1].samples);
        assert_ne!(s[2].id, s[1].id);
    }

    #[test]
    fn a_text_box_written_in_on_both_sides_stands_twice() {
        let mut base = nb(1);
        base.pages[0].text_boxes = vec![text("old"), text("last")];
        let (mut local, mut remote) = (base.clone(), base.clone());
        local.pages[0].text_boxes[0].text = "ours".into();
        remote.pages[0].text_boxes[0].text = "theirs".into();
        let m = run(&base, &local, &remote);
        let page = &m.notebook.pages[0];
        let texts: Vec<&str> = page.text_boxes.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(m.notebook.pages.len(), 1);
        assert_eq!(texts, ["ours", "theirs", "last"]);
        let (ours, copy) = (&page.text_boxes[0], &page.text_boxes[1]);
        assert!(copy.y >= ours.y + ours.height, "both can be read");
        assert_eq!(
            m.conflicts,
            vec![Conflict {
                page_id: Some(page.id),
                kind: ConflictKind::BothEdited { copy_id: copy.id }
            }]
        );
    }

    #[test]
    fn different_fields_of_one_text_box_merge() {
        let mut base = nb(1);
        base.pages[0].text_boxes = vec![text("old")];
        let (mut local, mut remote) = (base.clone(), base.clone());
        let comment = |b: &str| CommentEntry {
            id: Uuid::new_v4(),
            author: String::new(),
            body: b.into(),
            timestamp: String::new(),
        };
        let (l, r) = (
            &mut local.pages[0].text_boxes[0],
            &mut remote.pages[0].text_boxes[0],
        );
        (l.x, l.comments) = (77.0, vec![comment("here")]);
        (r.x, r.text, r.comments) = (88.0, "new".into(), vec![comment("there")]);
        let m = run(&base, &local, &remote);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        let boxes = &m.notebook.pages[0].text_boxes;
        assert_eq!(boxes.len(), 1);
        assert_eq!((boxes[0].x, boxes[0].text.as_str()), (77.0, "new"));
        assert_eq!(boxes[0].comments.len(), 2);
    }

    #[test]
    fn an_edit_beats_a_deletion_inside_a_page() {
        let mut base = nb(1);
        base.pages[0].text_boxes = vec![text("a"), text("b"), text("c")];
        base.pages[0].strokes = vec![stroke(1.0, 5), stroke(2.0, 5)];
        let (mut local, mut remote) = (base.clone(), base.clone());
        local.pages[0].text_boxes.truncate(1); // b and c deleted here
        remote.pages[0].text_boxes[1].text = "b, longer".into();
        local.pages[0].strokes[0].translate(1.0, 1.0);
        remote.pages[0].strokes.clear();
        let m = run(&base, &local, &remote);
        let page = &m.notebook.pages[0];
        let texts: Vec<&str> = page.text_boxes.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["a", "b, longer"]);
        assert_eq!(page.strokes, vec![local.pages[0].strokes[0].clone()]);
        assert!(m.conflicts.is_empty());
    }

    #[test]
    fn layers_added_on_both_sides_are_all_there() {
        let mut base = nb(1);
        base.layers = vec![DocLayer::new("Ink")];
        let (mut local, mut remote) = (base.clone(), base.clone());
        local.layers.push(DocLayer::new("Here"));
        remote.layers.push(DocLayer::new("There"));
        let mut s = stroke(1.0, 5);
        s.layer_id = Some(remote.layers[1].id);
        remote.pages[0].strokes.push(s.clone());
        let m = run(&base, &local, &remote);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        let names: Vec<&str> = m.notebook.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Ink", "There", "Here"]);
        assert_eq!(m.notebook.pages[0].strokes, vec![s]);
        // One layer renamed on both sides: ours is kept and it is reported.
        local.layers[0].name = "Pen".into();
        remote.layers[0].name = "Pencil".into();
        let m = run(&base, &local, &remote);
        assert_eq!(m.notebook.layers.len(), 3);
        assert_eq!(m.notebook.layers[0].name, "Pen");
        assert_eq!(m.conflicts[0].kind, ConflictKind::Setting("layers".into()));
    }

    #[test]
    fn a_page_only_one_side_changed_is_taken_as_it_is() {
        let mut base = nb(1);
        base.pages[0].strokes = vec![stroke(1.0, 5)];
        base.pages[0].strokes[0].base_width_mm = f32::NAN; // not equal to itself
        base.pages[0].text_boxes = vec![text("a")];
        let mut changed = base.clone();
        changed.pages[0].strokes.push(stroke(2.0, 5));
        changed.pages[0].text_boxes[0].text = "b".into();
        changed.pages[0].sticky_notes.push(StickyNote::default());
        for (local, remote) in [(&base, &changed), (&changed, &base), (&changed, &changed)] {
            let m = run(&base, local, remote);
            assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
            assert_eq!(m.notebook.pages.len(), 1);
            assert!(same_text(&m.notebook.pages[0], &changed.pages[0]));
        }
        let m = run(&base, &base, &base);
        assert!(same_text(&m.notebook.pages[0], &base.pages[0]));
    }

    #[test]
    fn page_settings_merge_and_a_resized_page_is_kept_twice() {
        let base = nb(1);
        let (mut local, mut remote) = (base.clone(), base.clone());
        local.pages[0].bookmarked = true;
        local.pages[0].template = PaperTemplate::Grid;
        remote.pages[0].theme = PaperTheme::Dark;
        remote.pages[0].template = PaperTemplate::Dotted;
        let m = run(&base, &local, &remote);
        let page = &m.notebook.pages[0];
        assert!(page.bookmarked);
        assert_eq!(
            (page.template, page.theme),
            (PaperTemplate::Grid, PaperTheme::Dark)
        );
        assert_eq!(m.notebook.pages.len(), 1);
        assert_eq!(
            m.conflicts[0].kind,
            ConflictKind::Setting("template".into())
        );
        // Turned there, written on here: the places no longer match.
        remote.pages[0].rotate_cw();
        let m = run(&base, &local, &remote);
        assert_eq!(m.notebook.pages.len(), 2);
        assert!(same_text(&m.notebook.pages[0], &local.pages[0]));
    }

    #[test]
    fn items_without_a_clean_id_fall_back_to_an_extra_page() {
        let mut base = nb(1);
        let s = stroke(1.0, 5);
        base.pages[0].strokes = vec![s.clone(), s];
        let (mut local, mut remote) = (base.clone(), base.clone());
        local.pages[0].strokes.push(stroke(2.0, 5));
        remote.pages[0].strokes.push(stroke(3.0, 5));
        let m = run(&base, &local, &remote);
        assert_eq!(m.notebook.pages.len(), 2, "nothing may be dropped");
        assert_eq!(m.notebook.pages[0].strokes.len(), 3);
        assert_eq!(m.notebook.pages[1].strokes.len(), 3);
    }

    #[test]
    fn connectors_and_read_handwriting_are_not_doubled() {
        let mut base = nb(1);
        let line = VectorShape {
            points: vec![(0.0, 0.0), (10.0, 10.0)],
            ..Default::default()
        };
        let ink = stroke(1.0, 5);
        base.pages[0].connector_links = vec![ConnLink {
            shape_id: line.id,
            from: None,
            to: None,
            route: Route::default(),
            sig: 0,
        }];
        base.pages[0].shapes = vec![line];
        base.pages[0].strokes = vec![ink.clone()];
        let (mut local, mut remote) = (base.clone(), base.clone());
        for (n, x) in [(&mut local, 20.0), (&mut remote, 30.0)] {
            n.pages[0].shapes[0].points[1].0 = x;
            n.pages[0].recognized_ink.push(RecognizedInkSpan {
                id: Uuid::new_v4(),
                stroke_ids: vec![ink.id],
                bounds: ink.aabb,
                text: "word".into(),
                is_math: false,
                math_solution: None,
            });
        }
        let m = run(&base, &local, &remote);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        assert!(same_text(&m.notebook.pages[0], &local.pages[0]));
    }

    #[test]
    fn a_page_with_5000_strokes_merges_quickly() {
        let mut base = nb(1);
        base.pages[0].strokes = (0..5000).map(|i| stroke(i as f32 * 0.05, 100)).collect();
        let reload = |n: &Notebook| {
            // As after loading three files: nothing is shared in memory.
            let mut n = n.clone();
            for s in &mut n.pages[0].strokes {
                s.samples = std::sync::Arc::new(s.samples.to_vec());
            }
            n
        };
        let (mut local, mut remote) = (reload(&base), reload(&base));
        for i in 0..50 {
            local.pages[0].strokes[i].translate(1.0, 0.0);
            remote.pages[0].strokes[i + 25].translate(0.0, 1.0);
        }
        local.pages[0].strokes.push(stroke(1.0, 100));
        remote.pages[0].strokes.push(stroke(2.0, 100));
        let start = std::time::Instant::now();
        let m = run(&base, &local, &remote);
        let took = start.elapsed();
        assert_eq!(m.notebook.pages[0].strokes.len(), 5000 + 2 + 25);
        assert!(took.as_secs_f32() < 1.0, "took {took:?}");
    }
}
